//! acontese-amdlegacy (22/12/2026), diagnóstico: `LARP_SWE_PROBE=<pasta>` lê de volta o que a
//! simulação de água do título escreve (águas rasas e onda superficial), depois de cada
//! execução, para achar onde nasce um espigão. Desligado (padrão) não grava nada: nenhum
//! programa recebe [`Slots`].
//!
//! Cada captura copia a textura de saída (UAV) para um buffer de leitura; uma thread própria a
//! lê depois, escreve uma linha em `swe.csv` e guarda os bytes num anel em memória. Quando a
//! superfície passa de `LARP_SWE_PROBE_LIMITE` metros (padrão 3) do nível da água, o anel e as
//! capturas seguintes vão para `<pasta>\cap`. As barreiras das cópias podem esconder uma falta de
//! sincronização do título: uma série sem defeito com a sonda não prova nada sozinha.

use std::collections::{HashMap, VecDeque};
use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_SAMPLE_DESC;

/// O que uma execução escreveu: a letra vai no nome do arquivo e no `swe.csv`.
const PAPEIS: &[(&str, char, u32)] = &[
    ("CS_PreSim", 'P', 12),
    ("CS_ApplyDisturb", 'D', 12),
    ("CS_InitStateRT", 'I', 12),
    ("CS_Sweep", 'S', 12),
    ("CS_CopyTimestepResult", 'T', 13),
    ("CS_CreateQuadMask", 'M', u32::MAX),
    ("CS_SurfaceWaveSimUpdate", 'W', 6),
    ("CS_SurfaceWaveSimFilterX", 'X', 6),
    ("CS_SurfaceWaveSimFilterY", 'Y', 6),
];

/// Bytes lidos do bloco de constantes `b9` do título.
const CB: usize = 0x70;
/// Espera antes de ler um buffer: vários quadros de folga sobre a execução.
const ESPERA: Duration = Duration::from_millis(900);
const DESISTE: Duration = Duration::from_secs(8);
/// Teto do anel em memória e dos buffers de leitura.
const ANEL: usize = 2 << 30;
const LEITURA: u64 = 3 << 29;
/// Capturas gravadas depois do gatilho.
const DEPOIS: usize = 260;
const MARCA: [u8; 16] = [0x5a; 16];

pub(crate) struct Slots {
    papel: char,
    uavs: Vec<(u8, u32)>,
    cbv: Option<(u8, u32)>,
}

fn pasta() -> Option<&'static PathBuf> {
    static P: OnceLock<Option<PathBuf>> = OnceLock::new();
    P.get_or_init(|| {
        let v = std::env::var("LARP_SWE_PROBE").ok().filter(|v| !v.trim().is_empty())?;
        let p = PathBuf::from(v.trim());
        if let Err(e) = std::fs::create_dir_all(p.join("cap")) {
            tracing::warn!(%e, "[sweprobe] pasta não criada; sonda desligada");
            return None;
        }
        tracing::info!(pasta = %p.display(), limite = limite(), "[sweprobe] ligada");
        Some(p)
    })
    .as_ref()
}

fn limite() -> f32 {
    static L: OnceLock<f32> = OnceLock::new();
    *L.get_or_init(|| {
        std::env::var("LARP_SWE_PROBE_LIMITE").ok().and_then(|v| v.trim().parse().ok()).filter(|v: &f32| *v > 0.0).unwrap_or(3.0)
    })
}

/// As saídas de `shader` que a sonda lê; `None` com ela desligada.
pub(crate) fn slots(shader: &crate::pipeline::Shader, translated: &crate::pipeline::Translated) -> Option<Slots> {
    if shader.stage != "compute" {
        return None;
    }
    let name = shader.title_name()?;
    let &(_, papel, reg) = PAPEIS.iter().find(|(n, ..)| name.starts_with(n))?;
    pasta()?;
    let tabela = |kind, reg: u32| {
        translated
            .used
            .iter()
            .filter(|u| {
                u.kind == kind
                    && u.root == larp_shader::RootType::Table
                    && (reg == u32::MAX || u.lower_bound == reg)
                    && u.table_offset_dwords.is_multiple_of(8)
            })
            .map(|u| (u.slot, u.table_offset_dwords / 8))
            .collect::<Vec<_>>()
    };
    let uavs = tabela(larp_shader::ResourceType::Uav, reg);
    let cbv = tabela(larp_shader::ResourceType::Cbv, 9).first().copied();
    tracing::info!(shader = name, papel = %papel, ?uavs, ?cbv, "[sweprobe] programa");
    (!uavs.is_empty()).then_some(Slots { papel, uavs, cbv })
}

struct Buffer {
    res: ID3D12Resource,
    ptr: *mut u8,
    bytes: u64,
}
// SAFETY: o recurso é livre de thread em D3D12; o ponteiro é do mapa permanente dele, usado por
// uma captura de cada vez (o buffer sai da lista de livres e só volta depois de lido).
unsafe impl Send for Buffer {}

struct Captura {
    seq: u64,
    quadro: u64,
    papel: char,
    origem: u64,
    lista: usize,
    largura: u32,
    altura: u32,
    formato: u32,
    passo: usize,
    grupos: [u32; 3],
    cb: [u8; CB],
    quando: Instant,
    buffer: Buffer,
}

#[derive(Default)]
struct Estado {
    livres: HashMap<u64, Vec<Buffer>>,
    alocado: u64,
    fila: VecDeque<Captura>,
}

static ESTADO: Mutex<Option<Estado>> = Mutex::new(None);
static SEQ: AtomicU64 = AtomicU64::new(0);
static PERDIDAS: AtomicU64 = AtomicU64::new(0);

fn novo_buffer(device: &ID3D12Device, bytes: u64) -> Option<Buffer> {
    let heap = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_READBACK, ..Default::default() };
    let desc = D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
        Width: bytes,
        Height: 1,
        DepthOrArraySize: 1,
        MipLevels: 1,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
        ..Default::default()
    };
    let mut made: Option<ID3D12Resource> = None;
    // SAFETY: criação padrão de um buffer READBACK.
    unsafe { device.CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, D3D12_RESOURCE_STATE_COPY_DEST, None, &mut made) }
        .ok()?;
    let res = made?;
    crate::hostmem::committed(crate::hostmem::Pool::Diagnostics, &heap, &res);
    let mut ptr = std::ptr::null_mut();
    // SAFETY: buffer READBACK recém-criado, mapeado enquanto existir.
    unsafe { res.Map(0, None, Some(&mut ptr)) }.ok()?;
    (!ptr.is_null()).then_some(Buffer { res, ptr: ptr.cast(), bytes })
}

/// Grava em `list`, logo depois da execução, a cópia das saídas de `s`.
pub(crate) fn after(list: &crate::host::HostList, s: &Slots, tabela: impl Fn(u8) -> Option<u64>, grupos: [u32; 3]) {
    if crate::cardzones::world_frame() == 0 && s.papel != 'M' {
        return;
    }
    let mut cb = [0u8; CB];
    if let Some((slot, k)) = s.cbv
        && let Some(table) = tabela(slot)
        && let Some(crate::descriptor::View::Constant(address, size)) = crate::descriptor::view(table + u64::from(k) * 32)
        && address != 0
    {
        let n = (size as usize).min(CB);
        let src = crate::pieces::readable(address, n as u64, crate::pieces::Reader::Fill);
        crate::host::read_into(src as *const u8, &mut cb[..n]);
    }
    for &(slot, k) in &s.uavs {
        let Some(table) = tabela(slot) else { continue };
        let Some(crate::descriptor::View::Unordered(source, _, _)) = crate::descriptor::view(table + u64::from(k) * 32) else {
            continue;
        };
        let Some(tex) = crate::resource::host_copy_made(source as crate::object::This) else { continue };
        copia(list, s.papel, &tex.texture, source as u64, cb, grupos);
    }
}

fn copia(list: &crate::host::HostList, papel: char, tex: &ID3D12Resource, origem: u64, cb: [u8; CB], grupos: [u32; 3]) {
    let Some(host) = crate::host::host() else { return };
    let device: &ID3D12Device = &host.device;
    // SAFETY: textura viva, usada por esta lista.
    let desc = unsafe { tex.GetDesc() };
    if desc.Dimension != D3D12_RESOURCE_DIMENSION_TEXTURE2D {
        return;
    }
    let mut footprint = D3D12_PLACED_SUBRESOURCE_FOOTPRINT::default();
    let mut total = 0u64;
    // SAFETY: saídas válidas para o subrecurso 0.
    unsafe { device.GetCopyableFootprints(&desc, 0, 1, 0, Some(&mut footprint), None, None, Some(&mut total)) };
    if total == 0 {
        return;
    }
    // O passo de tempo é 1x1: o buffer guarda a marca inteira mesmo assim.
    let total = total.max(MARCA.len() as u64);
    let buffer = {
        let mut g = ESTADO.lock().unwrap_or_else(|e| e.into_inner());
        let e = g.get_or_insert_with(|| {
            std::thread::Builder::new().name("sweprobe".into()).spawn(le).ok();
            Estado::default()
        });
        match e.livres.get_mut(&total).and_then(Vec::pop) {
            Some(b) => Some(b),
            None if e.alocado + total <= LEITURA => {
                e.alocado += total;
                novo_buffer(device, total)
            }
            None => None,
        }
    };
    let Some(buffer) = buffer else {
        PERDIDAS.fetch_add(1, Ordering::Relaxed);
        return;
    };
    // SAFETY: `total >= 16` bytes mapeados, sem uso pela placa até a cópia desta lista.
    unsafe { std::ptr::copy_nonoverlapping(MARCA.as_ptr(), buffer.ptr, 16) };
    list.keep(&buffer.res);
    let [to, back] =
        crate::barriers::around(tex, [0, 1, 0, 1, 0, 1], crate::barriers::LAYOUT_UNORDERED_ACCESS, crate::barriers::ACCESS_COPY_SOURCE);
    let barreira = |b: &crate::barriers::Texture| {
        let group = D3D12_BARRIER_GROUP {
            Type: D3D12_BARRIER_TYPE_TEXTURE,
            NumBarriers: 1,
            Anonymous: D3D12_BARRIER_GROUP_0 {
                pTextureBarriers: (b as *const crate::barriers::Texture).cast::<D3D12_TEXTURE_BARRIER>(),
            },
        };
        // SAFETY: lista aberta; `group` aponta para `b`, vivo nesta chamada.
        unsafe { list.list7.Barrier(&[group]) };
    };
    barreira(&to);
    // SAFETY: lista aberta, textura em COPY_SOURCE, buffer de leitura mantido vivo pela lista.
    unsafe {
        let dst = D3D12_TEXTURE_COPY_LOCATION {
            pResource: std::mem::transmute_copy(&buffer.res),
            Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
            Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { PlacedFootprint: footprint },
        };
        let src = D3D12_TEXTURE_COPY_LOCATION {
            pResource: std::mem::transmute_copy(tex),
            Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
            Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: 0 },
        };
        list.list.CopyTextureRegion(&dst, 0, 0, 0, &src, None);
    }
    barreira(&back);
    let captura = Captura {
        seq: SEQ.fetch_add(1, Ordering::Relaxed),
        quadro: crate::frame::current(),
        papel,
        origem,
        lista: std::ptr::from_ref(list) as usize,
        largura: footprint.Footprint.Width,
        altura: footprint.Footprint.Height,
        formato: desc.Format.0 as u32,
        passo: footprint.Footprint.RowPitch as usize,
        grupos,
        cb,
        quando: Instant::now(),
        buffer,
    };
    if let Some(e) = ESTADO.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        e.fila.push_back(captura);
    }
}

/// (canais, 32 bits) dos formatos de ponto flutuante lidos; os outros só são gravados.
fn canais(formato: u32) -> Option<(usize, bool)> {
    match formato {
        1..=2 => Some((4, true)),
        9..=10 => Some((4, false)),
        15..=16 => Some((2, true)),
        33..=34 => Some((2, false)),
        39 | 41 => Some((1, true)),
        53..=54 => Some((1, false)),
        _ => None,
    }
}

fn meio(b: u16) -> f32 {
    let (s, e, f) = (u32::from(b >> 15), u32::from(b >> 10 & 0x1f), u32::from(b & 0x3ff));
    match e {
        0 => (f as f32) * 2.0f32.powi(-24) * if s != 0 { -1.0 } else { 1.0 },
        0x1f => f32::from_bits(s << 31 | 0x7f80_0000 | f << 13),
        _ => f32::from_bits(s << 31 | (e + 112) << 23 | f << 13),
    }
}

#[derive(Default)]
struct Resumo {
    desvio: f32,
    x: u32,
    y: u32,
    texel: [f32; 4],
    vel: f32,
    vx: u32,
    vy: u32,
    molhadas: u32,
    ruins: u32,
}

/// Maior afastamento da superfície ao nível `nivel` e maior velocidade. Quatro canais: altura da
/// coluna, duas quantidades de movimento e fundo (−1000 fora da água); um canal: a própria altura.
fn resume(d: &[u8], c: (usize, bool), largura: u32, altura: u32, nivel: f32) -> Resumo {
    let (n, inteiro) = c;
    let el = if inteiro { 4 } else { 2 };
    let mut r = Resumo::default();
    for (i, t) in d.chunks_exact(n * el).enumerate() {
        let v = |k: usize| {
            if inteiro {
                f32::from_le_bytes([t[k * 4], t[k * 4 + 1], t[k * 4 + 2], t[k * 4 + 3]])
            } else {
                meio(u16::from_le_bytes([t[k * 2], t[k * 2 + 1]]))
            }
        };
        let (x, y) = (i as u32 % largura, i as u32 / largura);
        if y >= altura {
            break;
        }
        let mut q = [0.0f32; 4];
        for (k, q) in q.iter_mut().enumerate().take(n) {
            *q = v(k);
        }
        if !q.iter().all(|v| v.is_finite()) {
            r.ruins += 1;
            continue;
        }
        let desvio = if n == 4 {
            if q[3] <= -999.0 {
                continue;
            }
            if q[0] > 0.001 {
                r.molhadas += 1;
                if q[0] > 0.05 {
                    let vel = q[1].hypot(q[2]) / q[0];
                    if vel > r.vel {
                        (r.vel, r.vx, r.vy) = (vel, x, y);
                    }
                }
            }
            // Película fina em terreno alto não é espigão: só conta coluna de meio metro ou mais.
            if q[0] < 0.5 {
                continue;
            }
            q[0] + q[3] - nivel
        } else {
            q[0]
        };
        if desvio.abs() > r.desvio.abs() {
            (r.desvio, r.x, r.y, r.texel) = (desvio, x, y, q);
        }
    }
    r
}

struct Guardada {
    nome: String,
    bytes: Vec<u8>,
}

fn le() {
    let Some(pasta) = pasta() else { return };
    let Ok(arq) = std::fs::File::create(pasta.join("swe.csv")) else { return };
    let mut csv = std::io::BufWriter::new(arq);
    let _ = writeln!(
        csv,
        "ms,seq,quadro,papel,origem,lista,largura,altura,formato,gx,gy,gz,desvio,x,y,h,qx,qy,fundo,vel,vx,vy,molhadas,ruins,{}",
        (0..CB / 4).map(|i| format!("cb{:02x}", i * 4)).collect::<Vec<_>>().join(",")
    );
    let inicio = Instant::now();
    let mut anel: VecDeque<std::sync::Arc<Guardada>> = VecDeque::new();
    let mut no_anel = 0usize;
    let mut resta = 0usize;
    let mut eventos = 0u32;
    let mut ruins_antes: HashMap<char, u32> = HashMap::new();
    let mut eventos_ruins = 0u32;
    let mut filtros = 0u32;
    let mut mascaras = 0u32;
    // Amostras sem defeito: a cadeia de dois quadros aos 40 s e a cada 60 s de sonda.
    let mut proxima = Duration::from_secs(40);
    let mut amostra: Option<u64> = None;
    let mut despejo = Instant::now();
    // O disco numa thread própria: gravar o anel não atrasa a leitura das capturas seguintes.
    let (grava, recebe) = std::sync::mpsc::channel::<std::sync::Arc<Guardada>>();
    let _ = std::thread::Builder::new().name("sweprobe-disco".into()).spawn(move || {
        for g in recebe {
            let _ = std::fs::write(pasta.join("cap").join(&g.nome), &g.bytes);
        }
    });
    let grava = |g: &std::sync::Arc<Guardada>| {
        let _ = grava.send(g.clone());
    };
    loop {
        let pronta = {
            let mut g = ESTADO.lock().unwrap_or_else(|e| e.into_inner());
            g.as_mut().and_then(|e| {
                let c = e.fila.front()?;
                (c.quando.elapsed() >= ESPERA).then(|| e.fila.pop_front()).flatten()
            })
        };
        let Some(c) = pronta else {
            if despejo.elapsed() > Duration::from_secs(1) {
                let _ = csv.flush();
                despejo = Instant::now();
            }
            std::thread::sleep(Duration::from_millis(3));
            continue;
        };
        let len = c.passo * (c.altura as usize - 1);
        let linha = (c.buffer.bytes as usize - len).min(c.passo);
        // SAFETY: o mapa tem `bytes` bytes; a placa terminou a cópia (a marca some) ou não a fez.
        let mapa = unsafe { std::slice::from_raw_parts(c.buffer.ptr, c.buffer.bytes as usize) };
        // A marca só vale até onde a cópia escreve (a textura 1x1 cobre 4 bytes).
        let marca = (c.passo * (c.altura as usize - 1) + c.largura as usize * 2).min(MARCA.len());
        if mapa[..marca] == MARCA[..marca] && c.quando.elapsed() < DESISTE {
            let mut g = ESTADO.lock().unwrap_or_else(|e| e.into_inner());
            // (vai para o fim: a lista dela ainda não rodou, as outras não esperam por isso)
            if let Some(e) = g.as_mut() {
                e.fila.push_back(c);
            }
            drop(g);
            std::thread::sleep(Duration::from_millis(1));
            continue;
        }
        let feita = mapa[..marca] != MARCA[..marca];
        let mut dados = Vec::new();
        if feita {
            dados.reserve_exact(linha * c.altura as usize);
            for y in 0..c.altura as usize {
                dados.extend_from_slice(&mapa[y * c.passo..y * c.passo + linha]);
            }
        }
        let f = |o: usize| f32::from_le_bytes([c.cb[o], c.cb[o + 1], c.cb[o + 2], c.cb[o + 3]]);
        // (a última linha do rodapé pode ser mais curta que o passo: os texels úteis bastam)
        let r = match canais(c.formato).filter(|_| feita) {
            Some(k) => {
                let util = c.largura as usize * k.0 * if k.1 { 4 } else { 2 };
                if linha > util {
                    let mut junto = Vec::with_capacity(util * c.altura as usize);
                    for y in 0..c.altura as usize {
                        junto.extend_from_slice(&dados[y * linha..y * linha + util]);
                    }
                    dados = junto;
                }
                resume(&dados, k, c.largura, c.altura, f(0x34))
            }
            None => Resumo::default(),
        };
        let _ = writeln!(
            csv,
            "{},{},{},{},{:x},{:x},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{}",
            inicio.elapsed().as_millis() as i64 - c.quando.elapsed().as_millis() as i64,
            c.seq,
            c.quadro,
            if feita { c.papel } else { '-' },
            c.origem,
            c.lista,
            c.largura,
            c.altura,
            c.formato,
            c.grupos[0],
            c.grupos[1],
            c.grupos[2],
            r.desvio,
            r.x,
            r.y,
            r.texel[0],
            r.texel[1],
            r.texel[2],
            r.texel[3],
            r.vel,
            r.vx,
            r.vy,
            r.molhadas,
            r.ruins,
            (0..CB / 4)
                .map(|i| format!("{:08x}", u32::from_le_bytes(c.cb[i * 4..i * 4 + 4].try_into().unwrap_or_default())))
                .collect::<Vec<_>>()
                .join(",")
        );
        if feita {
            let g = std::sync::Arc::new(Guardada {
                nome: format!(
                    "{:07}_q{:06}_{}_{:x}_{}x{}_f{}.bin",
                    c.seq, c.quadro, c.papel, c.origem, c.largura, c.altura, c.formato
                ),
                bytes: dados,
            });
            if c.papel == 'M' && mascaras < 60 {
                mascaras += 1;
                grava(&g);
            }
            if amostra.is_none() && inicio.elapsed() >= proxima {
                amostra = Some(c.quadro);
                proxima += Duration::from_secs(60);
            }
            let na_amostra = amostra.is_some_and(|q| c.quadro <= q + 2);
            if !na_amostra {
                amostra = None;
            }
            // O gatilho é a água rasa; a onda superficial tem as próprias unidades e entra pela metade.
            let passou = match c.papel {
                'S' | 'P' | 'D' => r.desvio.abs() > limite(),
                'W' => r.desvio.abs() > limite() * 0.5,
                _ => false,
            };
            // Lixo de um quadro no filtro da onda: guarda só o quadro dele e os vizinhos.
            if c.papel == 'X' && r.desvio.abs() > 0.5 && resta == 0 && filtros < 40 {
                filtros += 1;
                tracing::warn!(quadro = c.quadro, seq = c.seq, desvio = r.desvio, x = r.x, y = r.y, "[sweprobe] filtro da onda devolveu lixo");
                for g in anel.iter().skip(anel.len().saturating_sub(34)) {
                    grava(g);
                }
                resta = 4;
            }
            // Valor que não é número onde antes não havia nenhum: também interessa, uma vez só.
            let estragou = r.ruins > 0 && ruins_antes.insert(c.papel, r.ruins) == Some(0) && eventos_ruins == 0;
            if r.ruins == 0 {
                ruins_antes.insert(c.papel, 0);
            }
            if resta == 0 && (passou && eventos < 2 || estragou) {
                if passou {
                    eventos += 1;
                } else {
                    eventos_ruins += 1;
                }
                resta = DEPOIS;
                tracing::warn!(
                    evento = eventos, papel = %c.papel, quadro = c.quadro, seq = c.seq, desvio = r.desvio, x = r.x, y = r.y, ruins = r.ruins,
                    no_anel = anel.len(), "[sweprobe] superfície passou do limite ou estragou: anel gravado"
                );
                for g in anel.drain(..) {
                    grava(&g);
                }
                no_anel = 0;
            }
            if resta > 0 {
                resta -= 1;
                grava(&g);
            } else {
                if na_amostra {
                    grava(&g);
                }
                no_anel += g.bytes.len();
                anel.push_back(g);
                while no_anel > ANEL {
                    let Some(v) = anel.pop_front() else { break };
                    no_anel -= v.bytes.len();
                }
            }
        }
        let bytes = c.buffer.bytes;
        let mut g = ESTADO.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(e) = g.as_mut() {
            e.livres.entry(bytes).or_default().push(c.buffer);
        }
        drop(g);
        if despejo.elapsed() > Duration::from_secs(1) {
            let _ = csv.flush();
            despejo = Instant::now();
            let perdidas = PERDIDAS.swap(0, Ordering::Relaxed);
            if perdidas != 0 {
                tracing::warn!(perdidas, "[sweprobe] capturas sem buffer livre neste segundo");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resumo_acha_a_coluna_mais_alta_e_ignora_terra() {
        let mut d = Vec::new();
        for q in [[2.0f32, 0.0, 0.0, -2.0], [9.0, 0.0, 0.0, -1000.0], [7.0, 14.0, 0.0, -1.0], [f32::NAN, 0.0, 0.0, 0.0]] {
            for v in q {
                d.extend_from_slice(&v.to_le_bytes());
            }
        }
        let r = resume(&d, (4, true), 2, 2, 0.5);
        assert_eq!((r.x, r.y, r.desvio, r.vel, r.molhadas, r.ruins), (0, 1, 5.5, 2.0, 2, 1));
    }

    #[test]
    fn meia_precisao() {
        assert_eq!((meio(0x3c00), meio(0xc000), meio(0x0001)), (1.0, -2.0, 2.0f32.powi(-24)));
        assert!(meio(0x7e00).is_nan() && meio(0x7c00).is_infinite());
    }
}
