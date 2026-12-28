//! acontese-amdlegacy, diagnóstico (`LARP_IB_DUMP=<pasta>`; só em execução): de vez em quando
//! os índices de um lote de "posicao: desenho indexado" são copiados atrás dos desenhos e
//! gravados em `<pasta>/ib_<n>.bin`, para medir fora do jogo quanto o cache de vértices da
//! placa aproveita. Nada do que é desenhado muda.
//! Arquivo: u32 partes; por parte 8 u32 (grupos diretos ou u32::MAX, os 5 do registro de
//! desenho, 0, 0) e `GRUPOS` grupos de 384 índices.

use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_SAMPLE_DESC;

use crate::host::HostList;

const PARTES: u64 = 512;
const GRUPOS: u64 = 16;
const GRUPO: u64 = crate::pipeline::posicao::BYTES;
const REG: u64 = 32;
const ARQUIVOS: u32 = 200;

fn pasta() -> Option<&'static std::path::PathBuf> {
    static P: OnceLock<Option<std::path::PathBuf>> = OnceLock::new();
    P.get_or_init(|| std::env::var_os("LARP_IB_DUMP").filter(|v| !v.is_empty()).map(Into::into)).as_ref()
}

pub(crate) struct Parte<'a> {
    pub(crate) offset: u64,
    pub(crate) grupos: Option<u32>,
    /// O registro de desenho da parte indireta.
    pub(crate) registro: Option<(&'a ID3D12Resource, u64)>,
}

struct Volta {
    buffer: ID3D12Resource,
    at: *const u32,
}
// SAFETY: recurso livre de thread; o ponteiro é do buffer mapeado, vivo até o fim do processo.
unsafe impl Send for Volta {}
unsafe impl Sync for Volta {}

fn volta() -> Option<&'static Volta> {
    static V: OnceLock<Option<Volta>> = OnceLock::new();
    V.get_or_init(|| {
        let device = &crate::host::host()?.device;
        let heap = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_READBACK, ..Default::default() };
        let desc = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
            Width: PARTES * (REG + GRUPOS * GRUPO),
            Height: 1,
            DepthOrArraySize: 1,
            MipLevels: 1,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
            ..Default::default()
        };
        let mut buffer: Option<ID3D12Resource> = None;
        let mut at = std::ptr::null_mut();
        // SAFETY: criação simples; um buffer de leitura pode ficar mapeado.
        unsafe {
            device
                .CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, D3D12_RESOURCE_STATE_COPY_DEST, None, &mut buffer)
                .ok()?;
            buffer.as_ref()?.Map(0, None, Some(&mut at)).ok()?;
        }
        Some(Volta { buffer: buffer?, at: at.cast_const().cast() })
    })
    .as_ref()
}

#[derive(Default)]
struct Estado {
    lista: Option<(u64, Instant, Vec<u32>)>,
    proxima: Option<Instant>,
    n: u32,
}
static ESTADO: Mutex<Estado> = Mutex::new(Estado { lista: None, proxima: None, n: 0 });

pub(crate) fn hora() -> bool {
    if pasta().is_none() {
        return false;
    }
    let mut e = ESTADO.lock().unwrap_or_else(|e| e.into_inner());
    if e.lista.as_ref().is_some_and(|l| l.1.elapsed() > Duration::from_secs(10)) {
        e.lista = None;
    }
    e.n < ARQUIVOS && e.lista.is_none() && e.proxima.is_none_or(|t| Instant::now() >= t)
}

/// `banco` em INDEX_BUFFER na entrada e na saída.
pub(crate) fn copia(list: &HostList, banco: &ID3D12Resource, tamanho: u64, partes: &[Parte]) {
    let Some(v) = volta() else { return };
    let mut e = ESTADO.lock().unwrap_or_else(|e| e.into_inner());
    // Intervalo quebrado, para cair em lotes diferentes do quadro.
    e.proxima = Some(Instant::now() + Duration::from_millis(3013 + u64::from(e.n % 7) * 5));
    let l = &list.list;
    let mut diretos = Vec::new();
    // SAFETY: lista aberta; toda cópia fica dentro dos dois buffers (`partes` até PARTES, a
    // origem cortada em `tamanho`).
    unsafe {
        let lido = D3D12_RESOURCE_STATE_COPY_SOURCE;
        l.ResourceBarrier(&[crate::host::transition(banco, D3D12_RESOURCE_STATE_INDEX_BUFFER, lido)]);
        for (i, p) in partes.iter().take(PARTES as usize).enumerate() {
            let i = i as u64;
            let n = (GRUPOS * GRUPO).min(tamanho.saturating_sub(p.offset));
            if n != 0 {
                l.CopyBufferRegion(&v.buffer, PARTES * REG + i * GRUPOS * GRUPO, banco, p.offset, n);
            }
            if let Some((r, at)) = p.registro {
                l.ResourceBarrier(&[crate::host::transition(r, D3D12_RESOURCE_STATE_INDIRECT_ARGUMENT, lido)]);
                l.CopyBufferRegion(&v.buffer, i * REG + 4, r, at, 20);
                l.ResourceBarrier(&[crate::host::transition(r, lido, D3D12_RESOURCE_STATE_INDIRECT_ARGUMENT)]);
            }
            diretos.push(p.grupos.unwrap_or(u32::MAX));
        }
        l.ResourceBarrier(&[crate::host::transition(banco, lido, D3D12_RESOURCE_STATE_INDEX_BUFFER)]);
    }
    e.lista = Some((list.id(), Instant::now(), diretos));
}

pub(crate) fn chegou(lista: u64) {
    let Some(dir) = pasta() else { return };
    let mut e = ESTADO.lock().unwrap_or_else(|e| e.into_inner());
    if e.lista.as_ref().is_none_or(|l| l.0 != lista) {
        return;
    }
    let (Some((_, _, diretos)), Some(v)) = (e.lista.take(), volta()) else { return };
    let mut out = Vec::with_capacity(4 + diretos.len() * (REG + GRUPOS * GRUPO) as usize);
    out.extend((diretos.len() as u32).to_le_bytes());
    for (i, d) in diretos.iter().enumerate() {
        // SAFETY: buffer mapeado, escrito pela lista que já rodou; `i` abaixo de PARTES.
        let (reg, dados) = unsafe {
            (
                std::slice::from_raw_parts(v.at.add(i * REG as usize / 4), REG as usize / 4),
                std::slice::from_raw_parts(
                    v.at.add((PARTES * REG + i as u64 * GRUPOS * GRUPO) as usize / 4),
                    (GRUPOS * GRUPO) as usize / 4,
                ),
            )
        };
        out.extend(d.to_le_bytes());
        reg[1..].iter().chain(dados).for_each(|w| out.extend(w.to_le_bytes()));
    }
    let _ = std::fs::create_dir_all(dir);
    let _ = std::fs::write(dir.join(format!("ib_{:03}.bin", e.n)), out);
    e.n += 1;
}
