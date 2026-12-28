//! A neutral image in place of the hits' shading of the title's ray tracing,
//! left out on a card without inline ray queries (`LARP_RT_SKIP_DEAD=5`).
//!
//! The title shades the hits its rays found in `CS_RaytracingResolve`: a
//! first stage of small programs and a second of large ones (the shading),
//! some 690 indirect executions a frame whose fixed cost is ~6 ms on the
//! RX 580 (measured 2026-12-14, city, A/B/A of `LARP_RT_SKIP_DEAD` 2 against
//! 1). Left out (level 2), the image the shading writes keeps the memory it
//! had, which the passes after it read: specks of changing colours on glossy
//! surfaces (2026-12-09). Level 5 leaves out the second stage only (its
//! families by name, [`is_shading`]; the first stage, whose buffers and 3D
//! image feed other counts, runs) and in its place clears each 2D image in
//! its tables to a neutral value, once a frame: what it held from before is
//! gone, at the cost of a clear (`vkCmdClearColorImage` in vkd3d-proton).
//!
//! The title's miss program (`CS_RayMiss`) may write the same image (the
//! sky's light for the rays that missed): a clear after it would erase
//! that. An image cleared this frame is not cleared again; one the miss
//! program wrote this frame before any shading met it is left as it is
//! (counted, said once), and from then on, as one the shading met before,
//! cleared right before the miss program's next run.
//!
//! What the shading would have written at a hit is not made: where the rays
//! found something (the voxel and fallback traces, which run) the image
//! holds the neutral value. Buffers of the shading are left as they are.
//!
//! `LARP_RT_NEUTRAL` (with `LARP_RT_SKIP_DEAD=5`): unset or `1` the neutral
//! value is (0, 0, 0, 1) (a hit with no light, as the shading writes it for
//! a hit without radiance) where the image's format is a float or unorm one,
//! zeros otherwise; `2` zeros; `0` or `off` no clear (only left out, as
//! level 2 did for this stage); `log` no clear, and the images met are
//! said (also at level 4, where the shading runs).

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};

use windows::Win32::Graphics::Direct3D12::*;
use windows::core::Interface;

use crate::host::HostList;

/// What a title program is to this.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Role {
    /// A program of the hits' shading, left out: its 2D images get the
    /// neutral value.
    Shading,
    /// A miss program, which runs: the images of the shading it writes are
    /// cleared before it.
    Miss,
    /// Volumetric fog gather (`CS_Gather_Classified_*`): its UAVs are neutralized
    /// before skipping its compute dispatches (`LARP_FOG_NEUTRAL`).
    Fog,
}

/// The second stage of `CS_RaytracingResolve` (the shading of hits): its
/// families, by the name in the container (`scratch\rt_resolve\names.txt`,
/// 2026-12-14). Each writes a 2D image (`RWTexture2D<float4>`), some also
/// typed buffers. A family not listed (a first-stage one: f21e9178,
/// c2566347, 14a87528, dcbebc34, with a 3D image and counts; or one not seen,
/// as 0db46314) runs.
const SHADING: [&[u8]; 12] = [
    b"CS_RaytracingResolve_ae7b7f3c",
    b"CS_RaytracingResolve_b1139868",
    b"CS_RaytracingResolve_a463d683",
    b"CS_RaytracingResolve_f1ab080b",
    b"CS_RaytracingResolve_a26571a0",
    b"CS_RaytracingResolve_c5cb017e",
    b"CS_RaytracingResolve_bfd1648e",
    b"CS_RaytracingResolve_a8cec51c",
    b"CS_RaytracingResolve_21a3730e",
    b"CS_RaytracingResolve_18a17e12",
    b"CS_RaytracingResolve_c6735e5f",
    b"CS_RaytracingResolve_a56bfb9c",
];

fn has(c: &[u8], needle: &[u8]) -> bool {
    c.windows(needle.len()).any(|w| w == needle)
}

/// Whether the container `c` is a program of the hits' shading
/// ([`SHADING`]).
pub(crate) fn is_shading(c: &[u8]) -> bool {
    SHADING.iter().any(|name| has(c, name))
}

/// As quatro famílias do 1º estágio de `CS_RaytracingResolve`, já provadas com
/// 0 grupos em 116.755 execuções sob `LARP_RT_EMPTY=1` (censo de 16/12/2026).
const RESOLVE_STAGE1: [&[u8]; 4] = [
    b"CS_RaytracingResolve_f21e9178",
    b"CS_RaytracingResolve_c2566347",
    b"CS_RaytracingResolve_14a87528",
    b"CS_RaytracingResolve_dcbebc34",
];

/// Whether the container `c` is a first-stage `CS_RaytracingResolve` program
/// ([`RESOLVE_STAGE1`]).
pub(crate) fn is_resolve_stage1(c: &[u8]) -> bool {
    RESOLVE_STAGE1.iter().any(|name| has(c, name))
}

/// Whether the container `c` is a volumetric fog gather program.
pub(crate) fn is_fog(c: &[u8]) -> bool {
    has(c, b"CS_Gather_Classified_")
}

/// The part of the program of the container `c`.
pub(crate) fn role(c: &[u8]) -> Option<Role> {
    if is_shading(c) {
        Some(Role::Shading)
    } else if has(c, b"CS_RayMiss") {
        Some(Role::Miss)
    } else if fog_on() && is_fog(c) {
        Some(Role::Fog)
    } else {
        None
    }
}

/// A pipeline's part ([`Role`]), the places of its unordered views in its
/// tables (root parameter, dwords), and its root constants' parameters.
#[derive(Debug)]
pub(crate) struct Places {
    pub(crate) role: Role,
    pub(crate) images: Box<[(u8, u32)]>,
    pub(crate) constants: Box<[u8]>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Mode {
    Off,
    Log,
    AlphaOne,
    Zero,
}

fn mode() -> Mode {
    static MODE: OnceLock<Mode> = OnceLock::new();
    *MODE.get_or_init(|| {
        let set = std::env::var("LARP_RT_NEUTRAL").unwrap_or_default();
        let mode = match set.trim() {
            "" | "1" => Mode::AlphaOne,
            "2" => Mode::Zero,
            "0" | "off" => Mode::Off,
            "log" => Mode::Log,
            other => {
                tracing::warn!(
                    set = other,
                    "LARP_RT_NEUTRAL: not 0, 1, 2, off or log; 1 taken"
                );
                Mode::AlphaOne
            }
        };
        tracing::info!(
            ?mode,
            "ray tracing's hits' shading: the neutral image in its place (LARP_RT_NEUTRAL)"
        );
        mode
    })
}

/// Whether anything is done at `LARP_RT_SKIP_DEAD` `level`: at 5 unless
/// off; with `log`, at 4 too.
pub(crate) fn on(level: u8) -> bool {
    match level {
        5 => mode() != Mode::Off,
        4 => mode() == Mode::Log,
        _ => false,
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum FogMode {
    Off,
    Log,
    /// Clear Texture3D UAVs only with (0, 0, 0, 1)
    AlphaOne3d,
    /// Clear Texture3D UAVs only with (0, 0, 0, 0)
    Zero3d,
    /// Clear Texture2D + Texture3D UAVs with (0, 0, 0, 1)
    AlphaOneAll,
    /// Clear Texture2D + Texture3D UAVs with (0, 0, 0, 0)
    ZeroAll,
    /// Mode 5: DXGI 24 (3D & 2D) -> (1, 1, 1, 1); DXGI 26/10 -> (0, 0, 0, 0); DXGI 54 -> skip
    TransmittanceOne,
    /// Mode 6: Texture3D only (DXGI 24 -> (1, 1, 1, 1), others -> (0, 0, 0, 0)); Texture2D -> skip
    TransmittanceOne3d,
    /// Mode 7: DXGI 24 (3D & 2D) -> (1, 1, 1, 1); all others -> (0, 0, 0, 0)
    TransmittanceOneAll,
}

fn fog_mode() -> FogMode {
    static MODE: OnceLock<FogMode> = OnceLock::new();
    *MODE.get_or_init(|| {
        let set = std::env::var("LARP_FOG_NEUTRAL").unwrap_or_default();
        let mode = match set.trim() {
            "" | "0" | "off" => FogMode::Off,
            "log" => FogMode::Log,
            "1" => FogMode::AlphaOne3d,
            "2" => FogMode::Zero3d,
            "3" => FogMode::AlphaOneAll,
            "4" => FogMode::ZeroAll,
            "5" => FogMode::TransmittanceOne,
            "6" => FogMode::TransmittanceOne3d,
            "7" => FogMode::TransmittanceOneAll,
            other => {
                tracing::warn!(set = other, "LARP_FOG_NEUTRAL: not 0..7, off or log; off taken");
                FogMode::Off
            }
        };
        if mode != FogMode::Off {
            tracing::info!(?mode, "volumetric fog gather: neutral image mode (LARP_FOG_NEUTRAL)");
        }
        mode
    })
}

/// Computes the physical clear value for a volumetric fog UAV given `mode`, dimension (`is_3d`),
/// and view DXGI format. Returns `None` when the UAV must be left untouched.
fn fog_clear_value(mode: FogMode, is_3d: bool, format: u32) -> Option<[f32; 4]> {
    match mode {
        FogMode::Off | FogMode::Log => None,
        FogMode::AlphaOne3d => is_3d.then_some([0.0, 0.0, 0.0, 1.0]),
        FogMode::Zero3d => is_3d.then_some([0.0, 0.0, 0.0, 0.0]),
        FogMode::AlphaOneAll => Some([0.0, 0.0, 0.0, 1.0]),
        FogMode::ZeroAll => Some([0.0, 0.0, 0.0, 0.0]),
        FogMode::TransmittanceOne => match format {
            24 => Some([1.0, 1.0, 1.0, 1.0]),
            54 => None,
            _ => Some([0.0, 0.0, 0.0, 0.0]),
        },
        FogMode::TransmittanceOne3d => {
            if !is_3d {
                None
            } else if format == 24 {
                Some([1.0, 1.0, 1.0, 1.0])
            } else {
                Some([0.0, 0.0, 0.0, 0.0])
            }
        }
        FogMode::TransmittanceOneAll => {
            if format == 24 {
                Some([1.0, 1.0, 1.0, 1.0])
            } else {
                Some([0.0, 0.0, 0.0, 0.0])
            }
        }
    }
}

pub(crate) fn fog_on() -> bool {
    fog_mode() != FogMode::Off
}

pub(crate) fn fog_is_log() -> bool {
    fog_mode() == FogMode::Log
}

/// True when `Role::Fog` should skip the compute dispatch itself (not `Off`, not `Log`,
/// and past boot warmup `world_frame >= 180`).
pub(crate) fn fog_skip_now() -> bool {
    !matches!(fog_mode(), FogMode::Off | FogMode::Log) && crate::cardzones::world_frame() >= 180
}

/// What to do with an image met.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Act {
    /// Cleared, the shading's.
    Clear,
    /// Cleared before the miss program writes it.
    BeforeMiss,
    /// Said only (`log`).
    Say,
}

/// The images (the title's resources) of this frame.
struct Seen {
    frame: u64,
    frame_was: u64,
    /// Cleared (or, with `log`, said) this frame.
    cleared: Vec<usize>,
    /// Written by a miss program this frame.
    missed: Vec<usize>,
    /// Met by the shading in any frame (at most [`LEARNED`]).
    learned: Vec<usize>,
}
static SEEN: Mutex<Seen> = Mutex::new(Seen {
    frame: u64::MAX,
    frame_was: 0,
    cleared: Vec::new(),
    missed: Vec::new(),
    learned: Vec::new(),
});
const LEARNED: usize = 256;

/// Clears, clears before the miss program, images left as the miss program
/// wrote them: since the last summary.
static COUNTS: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];
const SUMMARY_FRAMES: u64 = 600;

/// The title's unordered view `resource` met in a table of a program of
/// `role` (the shading's left out, or a miss program's about to run): what
/// to do with it now, if anything. Once a frame per image; an image is
/// taken for done whether or not the clear can be made.
pub(crate) fn meet(role: Role, resource: usize) -> Option<Act> {
    let frame = crate::frame::current();
    let log = if role == Role::Fog {
        fog_is_log()
    } else {
        mode() == Mode::Log
    };
    let mut seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
    if seen.frame != frame {
        seen.frame_was = if seen.frame == u64::MAX { frame } else { seen.frame };
        seen.frame = frame;
        seen.cleared.clear();
        seen.missed.clear();
        if frame / SUMMARY_FRAMES != seen.frame_was / SUMMARY_FRAMES {
            let [clears, before_miss, left, not_unordered] = [0, 1, 2, 3].map(|i| COUNTS[i].swap(0, Relaxed));
            tracing::info!(
                frame,
                clears,
                before_miss,
                left_as_the_miss_wrote = left,
                not_unordered,
                learned = seen.learned.len(),
                "ray tracing's hits' shading: neutral images since the last summary"
            );
        }
    }
    match role {
        Role::Shading => {
            if !seen.learned.contains(&resource) && seen.learned.len() < LEARNED {
                seen.learned.push(resource);
            }
            if seen.cleared.contains(&resource) {
                return None;
            }
            if seen.missed.contains(&resource) {
                // Cleared now it would lose the sky the miss program wrote.
                seen.cleared.push(resource);
                COUNTS[2].fetch_add(1, Relaxed);
                static ONCE: std::sync::Once = std::sync::Once::new();
                ONCE.call_once(|| {
                    tracing::warn!(
                        resource = format_args!("{resource:#x}"),
                        "ray tracing's hits' shading: an image the miss program wrote this frame, not cleared (from the next frame, cleared before the miss program)"
                    )
                });
                return None;
            }
            seen.cleared.push(resource);
            Some(if log { Act::Say } else { Act::Clear })
        }
        Role::Miss => {
            if !seen.missed.contains(&resource) {
                seen.missed.push(resource);
            }
            if !seen.learned.contains(&resource) || seen.cleared.contains(&resource) {
                return None;
            }
            seen.cleared.push(resource);
            Some(if log { Act::Say } else { Act::BeforeMiss })
        }
        Role::Fog => {
            if seen.cleared.contains(&resource) {
                return None;
            }
            seen.cleared.push(resource);
            Some(if log { Act::Say } else { Act::Clear })
        }
    }
}

/// An image met, as the host has it: its texture, the texture's
/// description, the view's format (host numbering), and the view's slot in
/// the heap the list has set.
pub(crate) struct Image {
    pub(crate) copy: std::sync::Arc<crate::resource::HostTexture>,
    pub(crate) of: D3D12_RESOURCE_DESC,
    pub(crate) format: u32,
    pub(crate) gpu: D3D12_GPU_DESCRIPTOR_HANDLE,
    pub(crate) cpu: D3D12_CPU_DESCRIPTOR_HANDLE,
}

/// Formats a float clear converts (one value, no reinterpretation): float
/// and unorm colour formats (DXGI numbering).
const FLOATS: [u32; 11] = [
    2,  // R32G32B32A32_FLOAT
    10, // R16G16B16A16_FLOAT
    11, // R16G16B16A16_UNORM
    16, // R32G32_FLOAT
    24, // R10G10B10A2_UNORM
    26, // R11G11B10_FLOAT
    28, // R8G8B8A8_UNORM
    34, // R16G16_FLOAT
    41, // R32_FLOAT
    54, // R16_FLOAT
    87, // B8G8R8A8_UNORM
];

/// Does `act` to `image` (the title's `resource`) in `list`, with the title's
/// root constants `words` said with it while the first few are said.
pub(crate) fn act(
    list: &HostList,
    act: Act,
    role: Role,
    resource: usize,
    image: Option<&Image>,
    words: impl FnOnce() -> Vec<u32>,
) {
    static SAID: AtomicU64 = AtomicU64::new(0);
    static FOG_SAID: AtomicU64 = AtomicU64::new(0);
    let say = act == Act::Say || SAID.load(Relaxed) < 32;
    let Some(image) = image else {
        if say && SAID.fetch_add(1, Relaxed) < 64 {
            tracing::info!(
                ?role,
                ?act,
                resource = format_args!("{resource:#x}"),
                "ray tracing's hits' shading: an image with no 2D host texture, not cleared"
            );
        }
        return;
    };
    if role == Role::Fog {
        let fmode = fog_mode();
        let cur_layout = list.layout_now(&image.copy);
        if FOG_SAID.load(Relaxed) < 40 {
            FOG_SAID.fetch_add(1, Relaxed);
            tracing::info!(
                ?role,
                ?act,
                frame = crate::frame::current(),
                resource = format_args!("{resource:#x}"),
                dim = image.of.Dimension.0,
                size = ?[image.of.Width, u64::from(image.of.Height)],
                depth = image.of.DepthOrArraySize,
                texture_format = image.of.Format.0,
                view_format = image.format,
                layout = ?cur_layout,
                "volumetric fog gather: image met"
            );
        }
        if act == Act::Say {
            return;
        }
        let is_3d = image.of.Dimension == D3D12_RESOURCE_DIMENSION_TEXTURE3D;
        let Some(clear_val) = fog_clear_value(fmode, is_3d, image.format) else {
            return;
        };
        let is_float = FLOATS.contains(&image.format);
        const UNORDERED_ACCESS: u32 = 0x8;
        list.uses(resource as crate::object::This, &image.copy, UNORDERED_ACCESS);
        list.keep(&image.copy.texture);
        let bracket = cur_layout
            .filter(|&l| !matches!(l, 3 | 20 | 26))
            .map(|l| crate::barriers::around_clear_uav(&image.copy.texture, l));
        if let Some([to, _]) = bracket {
            crate::barriers::record_textures(&list.list, &[to]);
        }
        // SAFETY: an open list with `image.cpu`/`gpu` from the active heap, bracketed into UNORDERED_ACCESS when needed.
        unsafe {
            if is_float {
                list.list.ClearUnorderedAccessViewFloat(
                    image.gpu,
                    image.cpu,
                    &image.copy.texture,
                    &clear_val,
                    &[],
                );
            } else {
                list.list.ClearUnorderedAccessViewUint(
                    image.gpu,
                    image.cpu,
                    &image.copy.texture,
                    &[0; 4],
                    &[],
                );
            }
        }
        if let Some([_, back]) = bracket {
            crate::barriers::record_textures(&list.list, &[back]);
        } else {
            let after = D3D12_GLOBAL_BARRIER {
                SyncBefore: D3D12_BARRIER_SYNC_CLEAR_UNORDERED_ACCESS_VIEW,
                SyncAfter: D3D12_BARRIER_SYNC_ALL,
                AccessBefore: D3D12_BARRIER_ACCESS_UNORDERED_ACCESS,
                AccessAfter: D3D12_BARRIER_ACCESS_COMMON,
            };
            let group = D3D12_BARRIER_GROUP {
                Type: D3D12_BARRIER_TYPE_GLOBAL,
                NumBarriers: 1,
                Anonymous: D3D12_BARRIER_GROUP_0 { pGlobalBarriers: &after },
            };
            unsafe { list.list7.Barrier(&[group]) };
        }
        list.must_run();
        return;
    }
    let float = mode() == Mode::AlphaOne && FLOATS.contains(&image.format);
    if say && SAID.fetch_add(1, Relaxed) < 64 {
        tracing::info!(
            ?role,
            ?act,
            frame = crate::frame::current(),
            resource = format_args!("{resource:#x}"),
            host = format_args!("{:#x}", image.copy.texture.as_raw() as usize),
            size = ?[image.of.Width, u64::from(image.of.Height)],
            dim = image.of.Dimension.0,
            depth = image.of.DepthOrArraySize,
            texture_format = image.of.Format.0,
            view_format = image.format,
            float,
            constants = ?words(),
            "ray tracing's hits' shading: an image met"
        );
    }
    if act == Act::Say {
        return;
    }
    // acontese-amdlegacy (revisão B2): vkd3d-proton limpa em GENERAL; só limpa a imagem que o título tem em
    // UNORDERED_ACCESS (3), DIRECT_QUEUE_UNORDERED_ACCESS (20) ou COMPUTE_QUEUE_UNORDERED_ACCESS (26).
    if let Some(layout) = list.layout_now(&image.copy)
        && !matches!(layout, 3 | 20 | 26)
    {
        COUNTS[3].fetch_add(1, Relaxed);
        return;
    }
    COUNTS[usize::from(act == Act::BeforeMiss)].fetch_add(1, Relaxed);
    // (Revisão B3) a escrita fica registrada na lista como a de um despacho.
    const UNORDERED_ACCESS: u32 = 0x8;
    list.uses(resource as crate::object::This, &image.copy, UNORDERED_ACCESS);
    list.keep(&image.copy.texture);
    // SAFETY: an open list; `cpu` and `gpu` are the host slot of an
    // unordered view of `texture` (a 2D texture, which the list holds), in
    // the heap the title's program was about to read it from. vkd3d-proton
    // reads the view from the CPU handle (`d3d12_desc_decode_metadata`),
    // orders the clear after the writes before it and before the work after
    // it (`clear_uav_builtin_ensure_visible_stage`,
    // `register_clear_uav_pending`), and clears in the image's general
    // layout, the one of an unordered view.
    unsafe {
        if float {
            list.list.ClearUnorderedAccessViewFloat(
                image.gpu,
                image.cpu,
                &image.copy.texture,
                &[0.0, 0.0, 0.0, 1.0],
                &[],
            );
        } else {
            list.list.ClearUnorderedAccessViewUint(
                image.gpu,
                image.cpu,
                &image.copy.texture,
                &[0; 4],
                &[],
            );
        }
    }
    // acontese-amdlegacy (revisão B1): o vkd3d só converte a pendência do clear em barreira numa barreira com
    // SyncBefore CLEAR_UAV ou ALL, ou no próximo draw/despacho; a barreira do título depois do shading pulado
    // tem SyncBefore COMPUTE_SHADING. Esta ordena o clear antes de tudo o que vem depois.
    let after = D3D12_GLOBAL_BARRIER {
        SyncBefore: D3D12_BARRIER_SYNC_CLEAR_UNORDERED_ACCESS_VIEW,
        SyncAfter: D3D12_BARRIER_SYNC_ALL,
        AccessBefore: D3D12_BARRIER_ACCESS_UNORDERED_ACCESS,
        AccessAfter: D3D12_BARRIER_ACCESS_COMMON,
    };
    let group = D3D12_BARRIER_GROUP {
        Type: D3D12_BARRIER_TYPE_GLOBAL,
        NumBarriers: 1,
        Anonymous: D3D12_BARRIER_GROUP_0 { pGlobalBarriers: &after },
    };
    // SAFETY: an open list; the barrier outlives the call.
    unsafe { list.list7.Barrier(&[group]) };
    list.must_run();
}

#[cfg(test)]
mod tests {
    use super::{FogMode, Role, fog_clear_value, is_fog, is_shading, role};

    #[test]
    fn finds_the_shading_by_family() {
        assert!(is_shading(b"..CS_RaytracingResolve_ae7b7f3c_Wrapped.."));
        assert!(is_shading(b"CS_RaytracingResolve_a56bfb9c_Wrapped"));
        assert!(!is_shading(b"CS_RaytracingResolve_f21e9178_Wrapped"));
        assert!(!is_shading(b"CS_RaytracingResolve_0db46314_Wrapped"));
        assert!(!is_shading(b"CS_RaytracingResolve_Opaque"));
        assert_eq!(
            role(b"CS_RaytracingResolve_b1139868_Wrapped"),
            Some(Role::Shading)
        );
        assert_eq!(role(b"CS_RayMiss_de6b91a6_Wrapped"), Some(Role::Miss));
        assert_eq!(
            role(b"CS_RayMiss_Volumetrics_3c5d8c00_Wrapped"),
            Some(Role::Miss)
        );
        assert_eq!(role(b"CS_RaytraceVBuffer_Voxels"), None);
    }

    #[test]
    fn finds_fog_gather_by_family() {
        assert!(is_fog(b"..CS_Gather_Classified_18_255b235d_Wrapped.."));
        assert!(!is_fog(b"CS_RayMiss"));
    }

    #[test]
    fn fog_clear_values_cover_modes_1_to_7() {
        for mode in [FogMode::Off, FogMode::Log] {
            for is_3d in [false, true] {
                for fmt in [10, 24, 26, 54] {
                    assert_eq!(fog_clear_value(mode, is_3d, fmt), None);
                }
            }
        }
        assert_eq!(fog_clear_value(FogMode::AlphaOne3d, true, 24), Some([0.0, 0.0, 0.0, 1.0]));
        assert_eq!(fog_clear_value(FogMode::AlphaOne3d, false, 24), None);
        assert_eq!(fog_clear_value(FogMode::Zero3d, true, 26), Some([0.0, 0.0, 0.0, 0.0]));
        assert_eq!(fog_clear_value(FogMode::Zero3d, false, 10), None);
        assert_eq!(fog_clear_value(FogMode::AlphaOneAll, false, 54), Some([0.0, 0.0, 0.0, 1.0]));
        assert_eq!(fog_clear_value(FogMode::ZeroAll, false, 24), Some([0.0, 0.0, 0.0, 0.0]));

        // Mode 5: TransmittanceOne
        assert_eq!(fog_clear_value(FogMode::TransmittanceOne, true, 24), Some([1.0, 1.0, 1.0, 1.0]));
        assert_eq!(fog_clear_value(FogMode::TransmittanceOne, true, 26), Some([0.0, 0.0, 0.0, 0.0]));
        assert_eq!(fog_clear_value(FogMode::TransmittanceOne, false, 24), Some([1.0, 1.0, 1.0, 1.0]));
        assert_eq!(fog_clear_value(FogMode::TransmittanceOne, false, 10), Some([0.0, 0.0, 0.0, 0.0]));
        assert_eq!(fog_clear_value(FogMode::TransmittanceOne, false, 54), None);

        // Mode 6: TransmittanceOne3d
        assert_eq!(fog_clear_value(FogMode::TransmittanceOne3d, true, 24), Some([1.0, 1.0, 1.0, 1.0]));
        assert_eq!(fog_clear_value(FogMode::TransmittanceOne3d, true, 26), Some([0.0, 0.0, 0.0, 0.0]));
        assert_eq!(fog_clear_value(FogMode::TransmittanceOne3d, false, 24), None);
        assert_eq!(fog_clear_value(FogMode::TransmittanceOne3d, false, 10), None);
        assert_eq!(fog_clear_value(FogMode::TransmittanceOne3d, false, 54), None);

        // Mode 7: TransmittanceOneAll
        assert_eq!(fog_clear_value(FogMode::TransmittanceOneAll, true, 24), Some([1.0, 1.0, 1.0, 1.0]));
        assert_eq!(fog_clear_value(FogMode::TransmittanceOneAll, true, 26), Some([0.0, 0.0, 0.0, 0.0]));
        assert_eq!(fog_clear_value(FogMode::TransmittanceOneAll, false, 24), Some([1.0, 1.0, 1.0, 1.0]));
        assert_eq!(fog_clear_value(FogMode::TransmittanceOneAll, false, 10), Some([0.0, 0.0, 0.0, 0.0]));
        assert_eq!(fog_clear_value(FogMode::TransmittanceOneAll, false, 54), Some([0.0, 0.0, 0.0, 0.0]));
    }
}
