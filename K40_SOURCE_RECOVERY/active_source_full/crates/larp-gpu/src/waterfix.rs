//! Diagnóstico e estabilização numérica CFL de `CS_SurfaceWaveSimUpdate`.
//!
//! O shader executa a PDE explícita de onda 2D sobre grade de 16×16 lendo
//! quatro constantes `f32` (`s24..s27`) a partir do offset `0x28..0x38` do CBV
//! `b7` na tabela de descritores. Quando `LARP_WATER_WAVE_DIAG=1` ou
//! `LARP_WATER_WAVE_CLAMP=<f|1>` estão ativos, o interceptador inspeciona
//! esses bytes na cópia de envio e, quando o clamp está ligado, redireciona o
//! slot da tabela para um slice de scratch da lista com `s25` limitado a `cap`
//! (e valores não-finitos sanitizados), sem mutar memória do título.

use std::sync::atomic::{AtomicU64, Ordering as AtomicOrdering};
use std::sync::{Mutex, Once, OnceLock};

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_SAMPLE_DESC;
use windows::core::InterfaceRef;

const DEFAULT_CLAMP_CAP: f32 = 0.45;
const CFL_HARD_MAX: f32 = 0.5;
const CBV_MIN_BYTES: usize = 0x38;
const OFF_S38: usize = 0x18;
const OFF_S39: usize = 0x1c;
const OFF_S24: usize = 0x28;
const OFF_S25: usize = 0x2c;
const OFF_S26: usize = 0x30;
const OFF_S27: usize = 0x34;

fn parse_diag(raw: Option<&str>) -> bool {
    let Some(v) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return false;
    };
    matches!(v.to_ascii_lowercase().as_str(), "1" | "on" | "true" | "yes")
}

fn parse_clamp_raw(raw: Option<&str>) -> (Option<f32>, Option<&'static str>) {
    let Some(v) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return (None, None);
    };
    match v.to_ascii_lowercase().as_str() {
        "0" | "off" | "false" | "no" => (None, None),
        "1" | "on" | "true" | "yes" => (Some(DEFAULT_CLAMP_CAP), None),
        _ => match v.parse::<f32>() {
            Ok(f) if f.is_finite() && f > 0.0 => {
                if f > CFL_HARD_MAX {
                    (Some(CFL_HARD_MAX), Some("above_cfl"))
                } else {
                    (Some(f), None)
                }
            }
            _ => (None, Some("invalid")),
        },
    }
}

pub(crate) fn diag_on() -> bool {
    static DIAG: OnceLock<bool> = OnceLock::new();
    *DIAG.get_or_init(|| {
        let val = std::env::var("LARP_WATER_WAVE_DIAG").ok();
        parse_diag(val.as_deref())
    })
}

pub(crate) fn clamp_cap() -> Option<f32> {
    static CLAMP: OnceLock<Option<f32>> = OnceLock::new();
    *CLAMP.get_or_init(|| {
        let raw = std::env::var("LARP_WATER_WAVE_CLAMP").ok();
        let (cap, warn_kind) = parse_clamp_raw(raw.as_deref());
        if let Some(kind) = warn_kind {
            let text = raw.as_deref().unwrap_or("");
            match kind {
                "above_cfl" => tracing::warn!(
                    value = text,
                    capped_to = CFL_HARD_MAX,
                    "[waterfix] LARP_WATER_WAVE_CLAMP > 0.5 excede limite CFL explícito 2D; limitado a 0.5"
                ),
                _ => tracing::warn!(
                    value = text,
                    "[waterfix] LARP_WATER_WAVE_CLAMP inválido; clamp desativado"
                ),
            }
        }
        cap
    })
}

pub(crate) fn probe_on() -> bool {
    static PROBE: OnceLock<bool> = OnceLock::new();
    *PROBE.get_or_init(|| {
        let val = std::env::var("LARP_WATER_WAVE_PROBE").ok();
        parse_diag(val.as_deref())
    })
}

#[inline]
pub(crate) fn active() -> bool {
    diag_on() || clamp_cap().is_some()
}

/// Descobre `(slot_raiz, indice_k)` do CBV `b7` em `CS_SurfaceWaveSimUpdate`.
pub(crate) fn cbv_slot(
    shader: &crate::pipeline::Shader,
    translated: &crate::pipeline::Translated,
) -> Option<(u8, u32)> {
    if shader.stage != "compute" {
        return None;
    }
    let name = shader.title_name()?;
    if !name.starts_with("CS_SurfaceWaveSimUpdate") {
        return None;
    }
    let entry = translated.used.iter().find(|u| {
        u.kind == larp_shader::ResourceType::Cbv
            && u.root == larp_shader::RootType::Table
            && u.lower_bound == 7
            && u.table_offset_dwords.is_multiple_of(8)
    })?;
    let k = entry.table_offset_dwords / 8;
    static MATCHED: Once = Once::new();
    MATCHED.call_once(|| {
        tracing::info!(
            shader = name,
            slot = entry.slot,
            k,
            table_offset_dwords = entry.table_offset_dwords,
            diag = diag_on(),
            clamp = ?clamp_cap(),
            "[waterfix] CBV b7 identificado"
        );
    });
    Some((entry.slot, k))
}

/// Descobre `(slot_raiz, indice_k)` da UAV `u0` (textura de saída) em `CS_SurfaceWaveSimUpdate`.
pub(crate) fn uav_slot(
    shader: &crate::pipeline::Shader,
    translated: &crate::pipeline::Translated,
) -> Option<(u8, u32)> {
    if shader.stage != "compute" {
        return None;
    }
    let name = shader.title_name()?;
    if !name.starts_with("CS_SurfaceWaveSimUpdate") {
        return None;
    }
    let entry = translated.used.iter().find(|u| {
        u.kind == larp_shader::ResourceType::Uav
            && u.root == larp_shader::RootType::Table
            && u.lower_bound == 6
            && u.table_offset_dwords.is_multiple_of(8)
    })?;
    let k = entry.table_offset_dwords / 8;
    if probe_on() {
        static MATCHED_UAV: Once = Once::new();
        MATCHED_UAV.call_once(|| {
            tracing::info!(
                shader = name,
                slot = entry.slot,
                k,
                table_offset_dwords = entry.table_offset_dwords,
                "[waterfix] UAV u0 de CS_SurfaceWaveSimUpdate identificada"
            );
        });
    }
    Some((entry.slot, k))
}

#[inline]
fn read_f32(bytes: &[u8], offset: usize) -> f32 {
    f32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap())
}

#[inline]
fn write_f32(bytes: &mut [u8], offset: usize, value: f32) {
    bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
}

/// Sanitiza e limita `s25` ao teto `cap`, retornando `true` apenas se algum bit mudou.
pub(crate) fn sanitize_wave_constants(bytes: &mut [u8], cap: f32) -> bool {
    if bytes.len() < CBV_MIN_BYTES {
        return false;
    }
    let s24 = read_f32(bytes, OFF_S24);
    let s25 = read_f32(bytes, OFF_S25);
    let s26 = read_f32(bytes, OFF_S26);
    let s27 = read_f32(bytes, OFF_S27);

    let new_s24 = if s24.is_finite() { s24 } else { 0.99 };
    let new_s25 = if !s25.is_finite() || s25 < 0.0 {
        0.0
    } else if s25 > cap {
        cap
    } else {
        s25
    };
    let new_s26 = if s26.is_finite() { s26 } else { 0.0 };
    let new_s27 = if s27.is_finite() { s27 } else { 0.0 };

    if new_s24.to_bits() == s24.to_bits()
        && new_s25.to_bits() == s25.to_bits()
        && new_s26.to_bits() == s26.to_bits()
        && new_s27.to_bits() == s27.to_bits()
    {
        return false;
    }

    write_f32(bytes, OFF_S24, new_s24);
    write_f32(bytes, OFF_S25, new_s25);
    write_f32(bytes, OFF_S26, new_s26);
    write_f32(bytes, OFF_S27, new_s27);
    true
}

struct MinMax {
    min: f32,
    max: f32,
}

impl MinMax {
    const fn new() -> Self {
        Self { min: f32::INFINITY, max: f32::NEG_INFINITY }
    }

    fn update(&mut self, v: f32) {
        if v.is_finite() {
            if v < self.min {
                self.min = v;
            }
            if v > self.max {
                self.max = v;
            }
        }
    }
}

struct DiagStats {
    calls: u64,
    s24: MinMax,
    s25: MinMax,
    s26: MinMax,
    s27: MinMax,
    gt_0_5: u64,
    gt_cap: u64,
    s27_neg: u64,
    nonfinite: u64,
    clamped: u64,
    last_spike_max: f32,
}

impl DiagStats {
    const fn new() -> Self {
        Self {
            calls: 0,
            s24: MinMax::new(),
            s25: MinMax::new(),
            s26: MinMax::new(),
            s27: MinMax::new(),
            gt_0_5: 0,
            gt_cap: 0,
            s27_neg: 0,
            nonfinite: 0,
            clamped: 0,
            last_spike_max: 0.5,
        }
    }
}

static STATS: Mutex<DiagStats> = Mutex::new(DiagStats::new());

fn classify_src(address: u64, size: u32) -> &'static str {
    let len64 = u64::from(size);
    let len_sz = size as usize;
    let addr_sz = address as usize;
    if crate::heapfeed::holds(address, len64) {
        "heapfeed"
    } else if crate::host::flights_write(addr_sz, addr_sz.saturating_add(len_sz)) {
        "flights_write"
    } else if crate::regions::owned(addr_sz, len_sz) {
        "owned"
    } else if crate::regions::in_execute_read(addr_sz, len_sz) {
        "execute_read"
    } else {
        "other"
    }
}

fn note_diag(
    address: u64,
    size: u32,
    s24: f32,
    s25: f32,
    s26: f32,
    s27: f32,
    s38: f32,
    s39: f32,
    cap: Option<f32>,
) {
    let src_kind = classify_src(address, size);
    let frame = crate::cardzones::world_frame();
    let mut st = STATS.lock().unwrap_or_else(|e| e.into_inner());
    st.calls += 1;
    st.s24.update(s24);
    st.s25.update(s25);
    st.s26.update(s26);
    st.s27.update(s27);

    let finite = s24.is_finite() && s25.is_finite() && s26.is_finite() && s27.is_finite();
    if !finite {
        st.nonfinite += 1;
    }
    if s25.is_finite() && s25 > 0.5 {
        st.gt_0_5 += 1;
    }
    if let Some(c) = cap
        && (!s25.is_finite() || s25 > c || s25 < 0.0 || !finite)
    {
        st.gt_cap += 1;
    }
    if s27.is_finite() && s27 < 0.0 {
        st.s27_neg += 1;
    }

    let spike = !s25.is_finite() || (s25 > st.last_spike_max + 0.05 && st.calls > 25);
    if s25.is_finite() && s25 > st.last_spike_max {
        st.last_spike_max = s25;
    }

    if st.calls <= 25 || spike {
        tracing::info!(
            calls = st.calls,
            frame,
            size,
            src_kind,
            s24,
            s25,
            s26,
            s27,
            s38,
            s39,
            "[waterfix] diag"
        );
    }
    if st.calls.is_multiple_of(120) {
        tracing::info!(
            calls = st.calls,
            frame,
            src_kind,
            s24_min = st.s24.min,
            s24_max = st.s24.max,
            s25_min = st.s25.min,
            s25_max = st.s25.max,
            s26_min = st.s26.min,
            s26_max = st.s26.max,
            s27_min = st.s27.min,
            s27_max = st.s27.max,
            gt_0_5 = st.gt_0_5,
            gt_cap = st.gt_cap,
            s27_neg = st.s27_neg,
            nonfinite = st.nonfinite,
            clamped = st.clamped,
            "[waterfix] resumo"
        );
    }
}

/// Inspeciona o CBV `b7` de `CS_SurfaceWaveSimUpdate` na tabela e, se o clamp
/// alterar algum parâmetro, grava uma cópia saneada em scratch da `HostList`.
pub(crate) fn inspect_and_prepare(
    list: &crate::host::HostList,
    table: u64,
    k: u32,
) -> Option<(ID3D12Resource, u64, u32)> {
    if !active() {
        return None;
    }
    let handle = table + u64::from(k) * 32;
    let Some(crate::descriptor::View::Constant(address, size)) = crate::descriptor::view(handle) else {
        if diag_on() {
            static BAD_VIEW: Once = Once::new();
            BAD_VIEW.call_once(|| {
                tracing::warn!(table = format_args!("{table:#x}"), k, "[waterfix] view em b7 não é Constant");
            });
        }
        return None;
    };
    if address == 0 || (size as usize) < CBV_MIN_BYTES {
        if diag_on() {
            static SMALL_VIEW: Once = Once::new();
            SMALL_VIEW.call_once(|| {
                tracing::warn!(address = format_args!("{address:#x}"), size, "[waterfix] CBV b7 nulo ou menor que 0x38");
            });
        }
        return None;
    }

    let len = size as usize;
    let src = crate::pieces::readable(address, u64::from(size), crate::pieces::Reader::Fill);
    let mut stack_buf = [0u8; 256];
    let mut heap_buf: Vec<u8> = Vec::new();
    let slice: &mut [u8] = if len <= stack_buf.len() {
        &mut stack_buf[..len]
    } else {
        heap_buf.resize(len, 0);
        &mut heap_buf[..len]
    };

    if !crate::host::read_into(src as *const u8, slice) {
        if diag_on() {
            static BAD_READ: Once = Once::new();
            BAD_READ.call_once(|| {
                tracing::warn!(address = format_args!("{address:#x}"), size, "[waterfix] read_into falhou ao ler CBV b7");
            });
        }
        return None;
    }

    let s38 = read_f32(slice, OFF_S38);
    let s39 = read_f32(slice, OFF_S39);
    let s24 = read_f32(slice, OFF_S24);
    let s25 = read_f32(slice, OFF_S25);
    let s26 = read_f32(slice, OFF_S26);
    let s27 = read_f32(slice, OFF_S27);
    let cap = clamp_cap();

    if diag_on() {
        note_diag(address, size, s24, s25, s26, s27, s38, s39, cap);
    }

    let cap = cap?;
    if !sanitize_wave_constants(slice, cap) {
        return None;
    }

    let (buffer, offset, _, to): (InterfaceRef<'_, ID3D12Resource>, u64, u64, *mut u8) =
        list.scratch_view(u64::from(size))?;
    // SAFETY: `to` aponta para `len.next_multiple_of(256) >= len` bytes em memória scratch exclusiva da lista.
    unsafe { std::ptr::copy_nonoverlapping(slice.as_ptr(), to, slice.len()) };

    let new_s25 = read_f32(slice, OFF_S25);
    {
        let mut st = STATS.lock().unwrap_or_else(|e| e.into_inner());
        st.clamped += 1;
    }
    static FIRST_CLAMP: Once = Once::new();
    FIRST_CLAMP.call_once(|| {
        tracing::info!(
            old_s25 = s25,
            new_s25,
            cap,
            s24,
            s26,
            s27,
            size,
            "[waterfix] primeiro clamp CFL aplicado em CS_SurfaceWaveSimUpdate"
        );
    });

    Some((buffer.to_owned(), offset, size))
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ProbeScan {
    pub(crate) min_h: f32,
    pub(crate) max_h: f32,
    pub(crate) abs_max_h: f32,
    pub(crate) max_x: u32,
    pub(crate) max_y: u32,
    pub(crate) nan_cnt: u64,
    pub(crate) inf_cnt: u64,
    pub(crate) nonzero_cnt: u64,
    pub(crate) max_other: f32,
}

#[inline]
fn f16_to_f32(bits: u16) -> f32 {
    let sign = u32::from((bits >> 15) & 1);
    let exp = u32::from((bits >> 10) & 0x1f);
    let frac = u32::from(bits & 0x3ff);
    if exp == 0x1f {
        if frac != 0 {
            f32::NAN
        } else if sign != 0 {
            f32::NEG_INFINITY
        } else {
            f32::INFINITY
        }
    } else if exp == 0 {
        if frac == 0 {
            if sign != 0 { -0.0 } else { 0.0 }
        } else {
            let v = (frac as f32) * (2.0_f32).powi(-24);
            if sign != 0 { -v } else { v }
        }
    } else {
        f32::from_bits((sign << 31) | ((exp + 112) << 23) | (frac << 13))
    }
}

/// Varre uma textura readback de altura de água (R32F, R16F, RG16F, RG32F, RGBA16F ou RGBA32F).
pub(crate) fn scan_heightfield_bytes(
    data: &[u8],
    width: u32,
    height: u32,
    row_pitch: usize,
    dxgi_format: u32,
) -> Option<ProbeScan> {
    let (channels, is_f32) = match dxgi_format {
        41 => (1usize, true),  // DXGI_FORMAT_R32_FLOAT
        54 => (1usize, false), // DXGI_FORMAT_R16_FLOAT
        16 => (2usize, true),  // DXGI_FORMAT_R32G32_FLOAT
        34 => (2usize, false), // DXGI_FORMAT_R16G16_FLOAT
        2 => (4usize, true),   // DXGI_FORMAT_R32G32B32A32_FLOAT
        10 => (4usize, false), // DXGI_FORMAT_R16G16B16A16_FLOAT
        _ => return None,
    };
    let elem_bytes = if is_f32 { 4usize } else { 2usize };
    let pixel_bytes = channels * elem_bytes;
    let row_min_bytes = (width as usize).checked_mul(pixel_bytes)?;
    if width == 0 || height == 0 || row_pitch < row_min_bytes {
        return None;
    }
    let required = (height as usize - 1).checked_mul(row_pitch)?.checked_add(row_min_bytes)?;
    if data.len() < required {
        return None;
    }

    let mut min_h = f32::INFINITY;
    let mut max_h = f32::NEG_INFINITY;
    let mut abs_max_h = 0.0_f32;
    let mut max_x = 0u32;
    let mut max_y = 0u32;
    let mut nan_cnt = 0u64;
    let mut inf_cnt = 0u64;
    let mut nonzero_cnt = 0u64;
    let mut max_other = 0.0_f32;

    for y in 0..height {
        let row_off = y as usize * row_pitch;
        for x in 0..width {
            let px_off = row_off + x as usize * pixel_bytes;
            for c in 0..channels {
                let c_off = px_off + c * elem_bytes;
                let v = if is_f32 {
                    f32::from_le_bytes(data[c_off..c_off + 4].try_into().unwrap())
                } else {
                    f16_to_f32(u16::from_le_bytes(data[c_off..c_off + 2].try_into().unwrap()))
                };
                if v.is_nan() {
                    nan_cnt += 1;
                    continue;
                }
                if v.is_infinite() {
                    inf_cnt += 1;
                    continue;
                }
                if v != 0.0 {
                    nonzero_cnt += 1;
                }
                if c == 0 {
                    if v < min_h {
                        min_h = v;
                    }
                    if v > max_h {
                        max_h = v;
                    }
                    let av = v.abs();
                    if av > abs_max_h {
                        abs_max_h = av;
                        max_x = x;
                        max_y = y;
                    }
                } else {
                    let av = v.abs();
                    if av > max_other {
                        max_other = av;
                    }
                }
            }
        }
    }

    Some(ProbeScan {
        min_h,
        max_h,
        abs_max_h,
        max_x,
        max_y,
        nan_cnt,
        inf_cnt,
        nonzero_cnt,
        max_other,
    })
}

const PROBE_RING_LEN: usize = 8;
const PROBE_STRIDE_CALLS: u64 = 15;

struct ProbeSlot {
    buffer: ID3D12Resource,
    cap_bytes: u64,
    occupied: bool,
    recorded_seq: u64,
    recorded_frame: u64,
    source_ptr: u64,
    sentinel_armed: bool,
    footprint: D3D12_PLACED_SUBRESOURCE_FOOTPRINT,
    width: u32,
    height: u32,
    format: u32,
}

// SAFETY: `ID3D12Resource` é thread-safe em D3D12 e protegido pelo `Mutex<ProbeRing>`.
unsafe impl Send for ProbeSlot {}

struct ProbeRing {
    sample_seq: u64,
    slots: [Option<ProbeSlot>; PROBE_RING_LEN],
}

impl ProbeRing {
    const fn new() -> Self {
        Self {
            sample_seq: 0,
            slots: [const { None }; PROBE_RING_LEN],
        }
    }
}

static PROBE_CALLS: AtomicU64 = AtomicU64::new(0);
static PROBE_RING: Mutex<ProbeRing> = Mutex::new(ProbeRing::new());

fn emit_probe_barrier(list7: &ID3D12GraphicsCommandList7, b: &crate::barriers::Texture) {
    let group = D3D12_BARRIER_GROUP {
        Type: D3D12_BARRIER_TYPE_TEXTURE,
        NumBarriers: 1,
        Anonymous: D3D12_BARRIER_GROUP_0 {
            pTextureBarriers: (b as *const crate::barriers::Texture).cast::<D3D12_TEXTURE_BARRIER>(),
        },
    };
    // SAFETY: `list7` é a command list aberta e `group` aponta para `b` vivo nesta chamada.
    unsafe { list7.Barrier(&[group]) };
}

/// Resolve a view da UAV `u_k` na tabela `table` sem silenciar falhas em `probe_on()`.
pub(crate) fn probe_uav_at(list: &crate::host::HostList, table: u64, u_k: u32, dispatch: [u32; 3]) {
    if !probe_on() {
        return;
    }
    let handle = table + u64::from(u_k) * 32;
    let Some(crate::descriptor::View::Unordered(source, _, _)) = crate::descriptor::view(handle) else {
        static BAD_UAV_VIEW: Once = Once::new();
        BAD_UAV_VIEW.call_once(|| {
            tracing::warn!(table = format_args!("{table:#x}"), u_k, "[waterfix] probe: slot UAV u0 não é View::Unordered");
        });
        return;
    };
    let Some(tex) = crate::resource::host_copy_made(source as crate::object::This) else {
        static NO_HOST_COPY: Once = Once::new();
        NO_HOST_COPY.call_once(|| {
            tracing::warn!(source = format_args!("{source:#x}"), u_k, "[waterfix] probe: host_copy_made retornou None para UAV u0");
        });
        return;
    };
    static FIRST_DISPATCH: Once = Once::new();
    FIRST_DISPATCH.call_once(|| {
        tracing::info!(
            dispatch_x = dispatch[0],
            dispatch_y = dispatch[1],
            dispatch_z = dispatch[2],
            source = format_args!("{source:#x}"),
            "[waterfix] probe primeiro dispatch de CS_SurfaceWaveSimUpdate"
        );
    });
    probe_uav_after_dispatch(list, &tex.texture, source as u64);
}

/// Em modo `LARP_WATER_WAVE_PROBE=1`, captura periodicamente a textura UAV `u0`
/// de `CS_SurfaceWaveSimUpdate` para um anel READBACK e registra `min/max/nan/inf`.
pub(crate) fn probe_uav_after_dispatch(list: &crate::host::HostList, tex: &ID3D12Resource, source_ptr: u64) {
    if !probe_on() {
        return;
    }
    let call_idx = PROBE_CALLS.fetch_add(1, AtomicOrdering::Relaxed) + 1;
    if call_idx != 1 && !call_idx.is_multiple_of(PROBE_STRIDE_CALLS) {
        return;
    }
    let Some(host) = crate::host::host() else {
        return;
    };
    let device = &host.device;

    // SAFETY: `tex` é uma `ID3D12Resource` viva vinculada a esta lista.
    let desc = unsafe { tex.GetDesc() };
    let width = desc.Width as u32;
    let height = desc.Height;
    let format = desc.Format.0 as u32;
    let mut footprint = D3D12_PLACED_SUBRESOURCE_FOOTPRINT::default();
    let mut total = 0u64;
    // SAFETY: argumentos válidos de saída para o subrecurso 0 de `desc`.
    unsafe {
        device.GetCopyableFootprints(&desc, 0, 1, 0, Some(&mut footprint), None, None, Some(&mut total));
    }
    if total == 0 {
        return;
    }

    static FIRST_DESC: Once = Once::new();
    FIRST_DESC.call_once(|| {
        tracing::info!(
            width,
            height,
            depth_or_array = desc.DepthOrArraySize,
            mips = desc.MipLevels,
            format,
            row_pitch = footprint.Footprint.RowPitch,
            total_bytes = total,
            "[waterfix] probe geometria da UAV u0 de CS_SurfaceWaveSimUpdate"
        );
    });

    let frame = crate::cardzones::world_frame();
    let scratch = list.scratch_view(16);
    let sentinel_armed = scratch.is_some();
    let mut ring = PROBE_RING.lock().unwrap_or_else(|e| e.into_inner());
    let seq = ring.sample_seq;
    ring.sample_seq = seq + 1;
    let idx = (seq as usize) % PROBE_RING_LEN;

    // Antes de sobrescrever `idx`, lê a amostra antiga (gravada há 8 amostras ≈ 120 frames).
    if let Some(slot) = ring.slots[idx].as_mut()
        && slot.occupied
        && slot.recorded_seq + (PROBE_RING_LEN as u64) <= seq
    {
        let mut ptr = std::ptr::null_mut();
        // SAFETY: recurso `READBACK` já concluído há ~8–10 s; mapeado somente para leitura.
        let mapped = unsafe { slot.buffer.Map(0, None, Some(&mut ptr)).is_ok() };
        if mapped && !ptr.is_null() {
            let len = slot.footprint.Footprint.RowPitch as usize * slot.height as usize;
            // SAFETY: `total_bytes >= len` para a pegada do subrecurso 0.
            let bytes = unsafe { std::slice::from_raw_parts(ptr.cast::<u8>(), len.min(slot.cap_bytes as usize)) };
            let overwritten = !slot.sentinel_armed || (bytes.len() >= 16 && !bytes[..16].iter().all(|&b| b == 0x55));
            if let Some(scan) = scan_heightfield_bytes(
                bytes,
                slot.width,
                slot.height,
                slot.footprint.Footprint.RowPitch as usize,
                slot.format,
            ) {
                tracing::info!(
                    sample = slot.recorded_seq,
                    frame = slot.recorded_frame,
                    src = format_args!("{:#x}", slot.source_ptr),
                    overwritten,
                    width = slot.width,
                    height = slot.height,
                    format = slot.format,
                    min_h = scan.min_h,
                    max_h = scan.max_h,
                    abs_max_h = scan.abs_max_h,
                    max_x = scan.max_x,
                    max_y = scan.max_y,
                    nan_cnt = scan.nan_cnt,
                    inf_cnt = scan.inf_cnt,
                    nonzero_cnt = scan.nonzero_cnt,
                    max_other = scan.max_other,
                    "[waterfix] probe"
                );
            } else {
                static UNSUPPORTED: Once = Once::new();
                let fmt = slot.format;
                UNSUPPORTED.call_once(|| {
                    tracing::warn!(format = fmt, "[waterfix] probe: formato DXGI ainda não suportado no scanner");
                });
            }
            // SAFETY: emparelhado com `Map` acima.
            unsafe { slot.buffer.Unmap(0, None) };
        }
        slot.occupied = false;
    }

    let need_alloc = ring.slots[idx]
        .as_ref()
        .is_none_or(|s| s.cap_bytes != total);
    if need_alloc {
        let heap = D3D12_HEAP_PROPERTIES {
            Type: D3D12_HEAP_TYPE_READBACK,
            ..Default::default()
        };
        let buf_desc = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
            Width: total,
            Height: 1,
            DepthOrArraySize: 1,
            MipLevels: 1,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
            ..Default::default()
        };
        let mut created: Option<ID3D12Resource> = None;
        // SAFETY: criação padrão de buffer READBACK.
        let ok = unsafe {
            device
                .CreateCommittedResource(
                    &heap,
                    D3D12_HEAP_FLAG_NONE,
                    &buf_desc,
                    D3D12_RESOURCE_STATE_COPY_DEST,
                    None,
                    &mut created,
                )
                .is_ok()
        };
        let Some(buffer) = created.filter(|_| ok) else {
            return;
        };
        crate::hostmem::committed(crate::hostmem::Pool::Diagnostics, &heap, &buffer);
        ring.slots[idx] = Some(ProbeSlot {
            buffer,
            cap_bytes: total,
            occupied: false,
            recorded_seq: 0,
            recorded_frame: 0,
            source_ptr: 0,
            sentinel_armed: false,
            footprint,
            width,
            height,
            format,
        });
    }

    let Some(slot) = ring.slots[idx].as_mut() else {
        return;
    };
    slot.occupied = true;
    slot.recorded_seq = seq;
    slot.recorded_frame = frame;
    slot.source_ptr = source_ptr;
    slot.sentinel_armed = sentinel_armed;
    slot.footprint = footprint;
    slot.width = width;
    slot.height = height;
    slot.format = format;
    let buf_clone = slot.buffer.clone();
    drop(ring);

    list.keep(&buf_clone);
    if let Some((scratch_buf, scratch_off, _, scratch_ptr)) = scratch {
        // SAFETY: `scratch_ptr` aponta para 16 bytes em memória scratch exclusiva da lista.
        unsafe { std::ptr::write_bytes(scratch_ptr, 0x55, 16) };
        // SAFETY: lista aberta, `buf_clone` em `COPY_DEST` mantido vivo pela lista e `scratch_buf` com >= 16 bytes em `scratch_off`.
        unsafe { list.list.CopyBufferRegion(&buf_clone, 0, &*scratch_buf, scratch_off, 16) };
        let global = D3D12_GLOBAL_BARRIER {
            SyncBefore: D3D12_BARRIER_SYNC_COPY,
            SyncAfter: D3D12_BARRIER_SYNC_COPY,
            AccessBefore: D3D12_BARRIER_ACCESS_COPY_DEST,
            AccessAfter: D3D12_BARRIER_ACCESS_COPY_DEST,
        };
        let group = D3D12_BARRIER_GROUP {
            Type: D3D12_BARRIER_TYPE_GLOBAL,
            NumBarriers: 1,
            Anonymous: D3D12_BARRIER_GROUP_0 { pGlobalBarriers: &global },
        };
        // SAFETY: `list.list7` é a command list aberta e `group` aponta para `global` vivo nesta chamada.
        unsafe { list.list7.Barrier(&[group]) };
    }
    let [to, back] = crate::barriers::around(
        tex,
        [0, 1, 0, 1, 0, 1],
        crate::barriers::LAYOUT_UNORDERED_ACCESS,
        crate::barriers::ACCESS_COPY_SOURCE,
    );
    emit_probe_barrier(&list.list7, &to);
    // SAFETY: lista aberta, textura em `COPY_SOURCE` e buffer readback em `COPY_DEST` mantido vivo pela lista.
    unsafe {
        let dst_loc = D3D12_TEXTURE_COPY_LOCATION {
            pResource: std::mem::transmute_copy(&buf_clone),
            Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
            Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 {
                PlacedFootprint: footprint,
            },
        };
        let src_loc = D3D12_TEXTURE_COPY_LOCATION {
            pResource: std::mem::transmute_copy(tex),
            Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
            Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: 0 },
        };
        list.list.CopyTextureRegion(&dst_loc, 0, 0, 0, &src_loc, None);
    }
    emit_probe_barrier(&list.list7, &back);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_clamp_handles_modes_and_bounds() {
        assert_eq!(parse_clamp_raw(None), (None, None));
        assert_eq!(parse_clamp_raw(Some("")), (None, None));
        assert_eq!(parse_clamp_raw(Some("0")), (None, None));
        assert_eq!(parse_clamp_raw(Some("off")), (None, None));
        assert_eq!(parse_clamp_raw(Some("1")), (Some(0.45), None));
        assert_eq!(parse_clamp_raw(Some("TRUE")), (Some(0.45), None));
        assert_eq!(parse_clamp_raw(Some("0.42")), (Some(0.42), None));
        assert_eq!(parse_clamp_raw(Some("0.80")), (Some(0.5), Some("above_cfl")));
        assert_eq!(parse_clamp_raw(Some("-0.1")), (None, Some("invalid")));
        assert_eq!(parse_clamp_raw(Some("NaN")), (None, Some("invalid")));
        assert!(parse_diag(Some("1")));
        assert!(parse_diag(Some("Yes")));
        assert!(!parse_diag(Some("0")));
    }

    #[test]
    fn sanitize_clamps_cfl_excess_and_preserves_stable_values() {
        let mut bytes = [0u8; 64];
        write_f32(&mut bytes, OFF_S24, 0.995);
        write_f32(&mut bytes, OFF_S25, 0.35);
        write_f32(&mut bytes, OFF_S26, 0.85);
        write_f32(&mut bytes, OFF_S27, 0.12);

        // Estável dentro do teto: zero alteração
        assert!(!sanitize_wave_constants(&mut bytes, 0.45));
        assert_eq!(read_f32(&bytes, OFF_S25), 0.35);

        // Acima do limite CFL: limita apenas s25 preservando os demais
        write_f32(&mut bytes, OFF_S25, 1.42);
        assert!(sanitize_wave_constants(&mut bytes, 0.45));
        assert_eq!(read_f32(&bytes, OFF_S24), 0.995);
        assert_eq!(read_f32(&bytes, OFF_S25), 0.45);
        assert_eq!(read_f32(&bytes, OFF_S26), 0.85);
        assert_eq!(read_f32(&bytes, OFF_S27), 0.12);

        // NaN/Inf/negativo em s25 -> 0.0, NaN em s24 -> 0.99, s26/s27 -> 0.0
        write_f32(&mut bytes, OFF_S24, f32::NAN);
        write_f32(&mut bytes, OFF_S25, f32::INFINITY);
        write_f32(&mut bytes, OFF_S26, f32::NEG_INFINITY);
        write_f32(&mut bytes, OFF_S27, f32::NAN);
        assert!(sanitize_wave_constants(&mut bytes, 0.45));
        assert_eq!(read_f32(&bytes, OFF_S24), 0.99);
        assert_eq!(read_f32(&bytes, OFF_S25), 0.0);
        assert_eq!(read_f32(&bytes, OFF_S26), 0.0);
        assert_eq!(read_f32(&bytes, OFF_S27), 0.0);

        // Buffer menor que CBV_MIN_BYTES
        let mut short = [0u8; 32];
        assert!(!sanitize_wave_constants(&mut short, 0.45));
    }

    #[test]
    fn probe_scans_r32f_and_r16f_heightfields_with_nan_and_inf() {
        // R32_FLOAT (format 41), 2x2, row_pitch 256
        let mut buf32 = vec![0u8; 2 * 256];
        buf32[0..4].copy_from_slice(&(-0.25_f32).to_le_bytes());
        buf32[4..8].copy_from_slice(&(12.5_f32).to_le_bytes());
        buf32[256..260].copy_from_slice(&f32::INFINITY.to_le_bytes());
        buf32[260..264].copy_from_slice(&f32::NAN.to_le_bytes());
        let s32 = scan_heightfield_bytes(&buf32, 2, 2, 256, 41).unwrap();
        assert_eq!(s32.min_h, -0.25);
        assert_eq!(s32.max_h, 12.5);
        assert_eq!(s32.abs_max_h, 12.5);
        assert_eq!((s32.max_x, s32.max_y), (1, 0));
        assert_eq!(s32.inf_cnt, 1);
        assert_eq!(s32.nan_cnt, 1);
        assert_eq!(s32.nonzero_cnt, 2);

        // R16_FLOAT (format 54), 2x1: [-1.5 (0xBE00), +3.25 (0x4280) -> wait: 3.25 = 0x4280? 0x4200=3.0, 0x4280=3.25]
        let mut buf16 = vec![0u8; 256];
        buf16[0..2].copy_from_slice(&0xBE00_u16.to_le_bytes()); // -1.5
        buf16[2..4].copy_from_slice(&0x4280_u16.to_le_bytes()); // +3.25
        let s16 = scan_heightfield_bytes(&buf16, 2, 1, 256, 54).unwrap();
        assert_eq!(s16.min_h, -1.5);
        assert_eq!(s16.max_h, 3.25);
        assert_eq!((s16.max_x, s16.max_y), (1, 0));
        assert_eq!((s16.inf_cnt, s16.nan_cnt), (0, 0));
        assert_eq!(s16.nonzero_cnt, 2);

        let zero16 = vec![0u8; 256];
        let sz = scan_heightfield_bytes(&zero16, 2, 1, 256, 54).unwrap();
        assert_eq!(sz.nonzero_cnt, 0);
    }
}
