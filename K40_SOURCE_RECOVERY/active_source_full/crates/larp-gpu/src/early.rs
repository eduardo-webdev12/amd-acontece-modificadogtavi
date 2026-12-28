//! acontese-amdlegacy (`LARP_FOG_EARLY=1`, with bit 5 of `LARP_ASYNC_PASS`): the march of the
//! volumetric fog runs on the compute queue beside the light of the screen probes and the tiled
//! lighting, not alone behind them.
//!
//! The march takes 2.7 to 3.4 ms on a small card with the card nearly empty: it lasts as long as
//! its longest wave. What it reads is there long before it: the volumes, the shadows, the probes'
//! alpha volume (the end of the irradiance cache's list). The title records it at the end of the
//! frame's lists, but it hands a whole frame to the card many milliseconds before the card gets to
//! it, so the order can still be changed:
//!
//! - the graphics queue stops at a **gate** before the screen probes' final gather ([`GATE`]);
//! - what the title submits meanwhile stands behind it, as behind a wait for a value;
//! - when the fog's lists come ([`MARCH`]), they and what they need ([`BEFORE`]) go ahead of all
//!   that, the march to the compute queue, and the gate opens;
//! - if they do not come within [`PATIENCE`], it opens without them.
//!
//! What follows is ordered against the march by what the lists share (`crate::host` `meet`).

use std::time::{Duration, Instant};

/// Roles of a host list ([`crate::host::HostList::role`]) next to `crate::latewait`'s.
pub(crate) const GATE: u8 = 2;
/// Runs on the graphics queue ahead of the march.
pub(crate) const BEFORE: u8 = 3;
/// The march and its last preparations: the compute queue's.
pub(crate) const MARCH: u8 = 4;

/// The stretch of the march (`crate::beside`).
pub(crate) const STRETCH: u8 = 6;

/// How long the gate stands at most.
const PATIENCE: Duration = Duration::from_millis(6);
/// In how many frames on end a texture of the fog's has to lie in another's memory to get its own.
const OFTEN: u32 = 60;

/// Whether it was asked for at the start.
pub(crate) fn on() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("LARP_FOG_EARLY").is_some_and(|v| v == "1"))
}

/// Whether it is on now.
pub(crate) fn now() -> bool {
    on() && crate::beside::asked(STRETCH) && crate::earlyfix::ready() && !crate::livre::fog(4)
}

/// What a program (its plain name) makes of the list that runs it; 0: nothing.
pub(crate) fn role(name: &str) -> u8 {
    if !on() {
        return 0;
    }
    match name {
        n if n.starts_with("CS_FinalGather") => GATE,
        "VS_FogVolumeProxy"
        | "CS_GatherDiffusion"
        | "CS_IntegrateDiffusion"
        | "CS_CacheWaterExtinctionAtCamera"
        | "CS_GenerateDiffusionMask"
        | "CS_DownsampleFarDistanceTargetDepth" => BEFORE,
        "CS_ResetRayTileArgs"
        | "CS_GenerateRayCoords"
        | "CS_ClearCloudPresenceTiles"
        | "CS_GeneratePrecisionVolume"
        | "CS_GeneratePrecisionVolumeDistanceField"
        | "CS_ClassifyRayTiles"
        | "CS_SortRayTiles" => MARCH,
        n if n.starts_with("CS_Gather_Classified_") => MARCH,
        _ => 0,
    }
}

/// A gate the graphics queue stands at.
#[derive(Clone, Copy)]
pub(crate) struct Gate(Instant);

impl Gate {
    pub(crate) fn new() -> Gate {
        Gate(Instant::now())
    }

    /// Whether the fog's lists did not come in time.
    pub(crate) fn over(self) -> bool {
        self.0.elapsed() >= PATIENCE
    }
}

/// Says how a gate opened: with `before` and `march` host lists gone ahead, or (`None`) without.
pub(crate) fn opened(gate: Gate, ahead: Option<(usize, usize)>) {
    use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
    static SEEN: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];
    static TOOK: AtomicU64 = AtomicU64::new(0);
    let us = gate.0.elapsed().as_micros() as u64;
    let took = TOOK.fetch_add(us, Relaxed) + us;
    let n = SEEN[usize::from(ahead.is_some())].fetch_add(1, Relaxed) + 1;
    if n <= 6 || n.is_power_of_two() {
        let other = SEEN[usize::from(ahead.is_none())].load(Relaxed);
        tracing::info!(times = n, other, ?ahead, us, mean_us = took / (n + other), "early fog: the gate opened");
    }
}

/// Says why the fog stays in its place: what one of its lists shares with one ahead of it.
pub(crate) fn shares(role: u8, why: u32, shared: &[String]) {
    use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
    static SEEN: AtomicU64 = AtomicU64::new(0);
    let n = SEEN.fetch_add(1, Relaxed) + 1;
    if n <= 12 || n.is_power_of_two() {
        tracing::info!(times = n, role, why, "early fog: it stays in its place, bound to a list ahead of it: {shared:?}");
    }
}

/// What the fog's lists use that lies in the same memory as something else the lists it goes ahead of
/// use: two of the title's resources that share pages (`crate::poolheap`), each whole only between
/// the title's own barriers. True if there is any: the title's order stays, and those of the fog's get
/// memory of their own from the next start on.
pub(crate) fn crowded(fog: &[&crate::host::HostList], passed: &[&crate::host::HostList]) -> bool {
    use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
    let gather = |lists: &[&crate::host::HostList]| {
        let mut all: Vec<_> = lists.iter().flat_map(|l| l.pooled()).collect();
        all.sort_by_key(|p| (p.1, p.0));
        all.dedup_by_key(|p| (p.1, p.0));
        all
    };
    let (ours, theirs) = (gather(fog), gather(passed));
    let mut found: Vec<(String, String)> = Vec::new();
    for (a, lies, shape) in &ours {
        for (b, other, of) in &theirs {
            if a != b && lies.0 == other.0 && lies.1 < other.2 && other.1 < lies.2 {
                found.push((crate::poolheap::shape_said(shape), crate::poolheap::shape_said(of)));
            }
        }
    }
    // How many frames on end each shape has been in the way. (Counted over the whole session, the few
    // frames out of their order added up, and every shape of the pool ended with memory of its own:
    // 47 shapes and 130 to 240 MB of the card's after a day of play.)
    static TIMES: std::sync::Mutex<std::collections::BTreeMap<String, u32>> =
        std::sync::Mutex::new(std::collections::BTreeMap::new());
    if found.is_empty() {
        TIMES.lock().unwrap_or_else(|e| e.into_inner()).clear();
        return false;
    }
    // Memory of its own costs the card's: only for what stands in the way frame after frame, not for
    // what a frame out of its order (a hitch) brings together once.
    {
        let mut times = TIMES.lock().unwrap_or_else(|e| e.into_inner());
        let now: std::collections::BTreeSet<&String> = found.iter().map(|f| &f.0).collect();
        times.retain(|shape, _| now.contains(shape));
        let often: Vec<String> = now
            .into_iter()
            .filter(|shape| {
                let n = times.entry((*shape).clone()).or_insert(0);
                *n += 1;
                *n == OFTEN
            })
            .cloned()
            .collect();
        if !often.is_empty() {
            crate::poolheap::keep_apart(&often);
        }
    }
    static SEEN: AtomicU64 = AtomicU64::new(0);
    let n = SEEN.fetch_add(1, Relaxed) + 1;
    if n <= 4 || n.is_power_of_two() {
        found.sort();
        found.dedup();
        tracing::info!(times = n, ours = ours.len(), theirs = theirs.len(), "early fog: it stays in its place, in the memory of others: {found:?}");
    }
    true
}
