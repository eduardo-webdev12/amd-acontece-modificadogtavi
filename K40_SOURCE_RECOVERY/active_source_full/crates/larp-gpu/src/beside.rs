//! acontese-amdlegacy (`LARP_ASYNC_PASS=<mask>`): stretches of the title's graphics lists that are
//! compute alone, and whose results are read much later, run on the card's compute queue beside
//! what follows them. The compute queue stands empty for two thirds of a frame while the graphics
//! queue runs work that keeps a tenth to a quarter of the card's units busy.
//!
//! - bit 0, sky: the light of the sky and the clouds, beside the frame's geometry;
//! - bit 1, shadows: the shadows of the picture's tiles, beside the light of the screen probes;
//! - bit 2, depth: the depth picture for the next frame's culling, beside the frame's end.
//! - bit 3, wind: the wind the plants read, beside the geometry that has none;
//! - bit 4, puddles: where the ground is wet, which nothing of the frame reads.
//! - bit 5, fog: the march of the volumetric fog, ahead of its place (`crate::early`);
//! - bit 6, clouds: the shape and the shadows of the clouds, ahead of the sky's light (bit 0);
//! - bit 7, matrices: the small nets that shape the faces;
//! - bit 8, skins: the persons' vertices;
//! - bit 9, light: not a stretch, the light around gathered in the shadows' (`crate::ambient`).
//!
//! **Recording** ([`crate::list`] `enter`, `leave`): a dispatch of a stretch's program in a graphics
//! list cuts the list, and goes to a compute host list; the first command that is none cuts it
//! again. A barrier between is held until it is known which side it stands on.
//!
//! **Submission** (`crate::list::stretches`): the stretch is a submission of its own to the compute
//! queue, behind all the graphics queue was sent before it. What follows it in the title's
//! submission goes beside it up to the first list that shares something with it, which goes
//! behind it with the rest. Later submissions are ordered against it as against the title's own
//! compute work (`crate::host` `meet`).

/// The stretches asked for at the start.
fn mask() -> u32 {
    static MASK: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
    *MASK.get_or_init(|| {
        let asked = std::env::var("LARP_ASYNC_PASS").ok().and_then(|v| v.trim().parse().ok()).unwrap_or(0);
        let mask = if crate::queues::real_compute() && crate::host::late() { asked } else { 0 };
        tracing::info!(asked, mask, "host queues: stretches of graphics lists run on the compute queue (LARP_ASYNC_PASS)");
        mask
    })
}

pub(crate) fn on() -> bool {
    mask() != 0
}

/// Whether the programs of `stretch` go to the compute queue now (`LARP_NOITE_CTL`'s `s=`, else
/// what was asked for at the start).
pub(crate) fn asked(stretch: u8) -> bool {
    stretch != 0 && crate::livre::stretches().unwrap_or_else(mask) >> (stretch - 1) & 1 != 0
}

/// A program's name without the hash and the wrapper the title's compiler adds.
pub(crate) fn plain(name: &str) -> &str {
    let name = name.strip_suffix("_Wrapped").unwrap_or(name);
    match name.rsplit_once('_') {
        Some((n, h)) if h.len() == 8 && h.bytes().all(|b| b.is_ascii_hexdigit()) => n,
        _ => name,
    }
}

/// The stretch a program belongs to (1..: the bit above plus one), 0: none.
pub(crate) fn stretch(name: Option<&str>) -> u8 {
    let Some(name) = name.map(plain) else { return 0 };
    match name {
        "CS_SkyAtmosphereLUT"
        | "CS_LightMap_NoAmbient"
        | "CS_CloudMultiScatteringCache_TimeSliced"
        | "CS_SkyRadianceCache"
        | "CS_AmbientMapClassifyClear"
        | "CS_AmbientMapClassify16_32"
        | "CS_AmbientMapSkyClassified32"
        | "CS_AmbientMapSkyClassified16"
        | "CS_LightMap"
        | "CS_LightMapPropagate"
        | "CS_AmbientMap"
        | "LightMixOutputCS_Scene_Emitters" => 1,
        n if n.starts_with("CS_ShadowRenderTiled") => 2,
        "CS_DepthUpscale" => 3,
        "CS_CopyWindFieldBeforeUpdateWithSmooth" | "CS_CopyLatestWindFieldForRenderingWithSmooth" => 4,
        "PuddleDetectCS" => 5,
        n if crate::early::role(n) == crate::early::MARCH => crate::early::STRETCH,
        "CS_DensityMap"
        | "CS_CloudMap"
        | "CS_CloudDensityField"
        | "CS_Transmittance"
        | "CS_MultipleScattering"
        | "CS_DensityShadowMapCheckerboard"
        | "CS_SkyView"
        | "CS_AerialPerspectiveVolumes"
        | "CS_DirectionalLightTransmittanceLUT"
        | "CS_DensityShadowBlur_V"
        | "CS_DensityShadowBlur_H"
        | "CS_RainMap"
        | "CS_DensityShadowMapMips"
        | "CS_DensityShadowUpscale"
        | "CS_WorldSpaceFogVolumeClusters"
        | "CS_FogVolumeMixer" => 7,
        n if n.starts_with("CS_") && (n.ends_with("Operation") || n.ends_with("Technique")) => 8,
        n if n.starts_with("CS_PedStandardSkinning") => 9,
        _ => 0,
    }
}

/// How a piece of a submission goes to the card ([`crate::list::stretches`]).
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub(crate) enum How {
    /// As the title sent it.
    #[default]
    Plain,
    /// A stretch: to the compute queue, behind all sent to the graphics queue.
    Stretch,
    /// Beside the stretches before it, with which it shares nothing.
    Beside,
    /// Behind them.
    Behind,
}

/// The compute queue's fence values the stretches of late end at, newest last.
static SENT: std::sync::Mutex<Vec<u64>> = std::sync::Mutex::new(Vec::new());

pub(crate) fn sent(fence: u64) {
    let mut sent = SENT.lock().unwrap_or_else(|e| e.into_inner());
    if sent.len() >= 8 {
        sent.remove(0);
    }
    sent.push(fence);
}

/// The newest stretch's fence value.
pub(crate) fn newest() -> u64 {
    SENT.lock().unwrap_or_else(|e| e.into_inner()).last().copied().unwrap_or(0)
}

thread_local! {
    static SKIP: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Runs `f`, a graphics submission known to share nothing with the stretches of its own title
/// submission.
pub(crate) fn beside<R>(skip: bool, f: impl FnOnce() -> R) -> R {
    SKIP.set(skip);
    let r = f();
    SKIP.set(false);
    r
}

/// Whether the submission being made was found to share nothing with the compute flight `fence`.
pub(crate) fn skips(fence: u64) -> bool {
    SKIP.get() && newest() == fence
}

pub(crate) fn said(stretch: usize, lists: &[(How, usize)]) {
    use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
    static SEEN: AtomicU64 = AtomicU64::new(0);
    let n = SEEN.fetch_add(1, Relaxed) + 1;
    if n <= 6 || n.is_power_of_two() {
        tracing::info!(times = n, stretch, ?lists, "beside: a submission with stretches for the compute queue");
    }
}

/// A barrier of the title's held between two dispatches ([`crate::list`] `held_back`).
pub(crate) enum Barrier {
    Groups(Vec<(u32, u32, Vec<u64>)>),
    Legacy(Vec<crate::list::Barrier>),
    Sync,
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_name_loses_its_hash_and_wrapper() {
        assert_eq!(super::plain("CS_LightMap_aae62d67_Wrapped"), "CS_LightMap");
        assert_eq!(super::plain("CS_LightMap_NoAmbient_aae62d67_Wrapped"), "CS_LightMap_NoAmbient");
        assert_eq!(super::plain("CS_FinalGather_0_1_1_0"), "CS_FinalGather_0_1_1_0");
    }
}
