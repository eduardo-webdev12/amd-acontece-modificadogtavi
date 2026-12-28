//! acontese-amdlegacy (`LARP_LATE_WATER=1`): the wait for the water simulation goes where its result
//! is read. A small graphics list of the title's waits for the compute queue's water simulation in
//! its middle and then copies the result into the water's textures; behind it, in the same
//! submission, stands the frame's whole geometry, which reads none of it (the water is drawn
//! after it). The console's card has the simulation done by then; on a smaller card the graphics
//! queue stands there, 0.4 to 1.2 ms a frame, with the geometry ready.
//!
//! Here the lists behind the wait that need nothing of it go ahead of it, up to the first that
//! does (the plants' lists read the simulated wind): from that one on the order stays the title's
//! (`crate::list::late_parts`).

/// Whether it is on.
pub(crate) fn on() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("LARP_LATE_WATER").is_some_and(|v| v == "1"))
}

/// The list that reads the water simulation (a host list's [`crate::host::HostList::role`]).
pub(crate) const READS_WATER: u8 = 1;

/// Says how often lists went ahead of the wait (`apart`, `ahead` of the part's `lists`) or none did.
pub(crate) fn said(apart: bool, ahead: usize, lists: usize) {
    use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
    static SEEN: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];
    let n = SEEN[usize::from(apart)].fetch_add(1, Relaxed) + 1;
    if n <= 3 || n.is_power_of_two() {
        tracing::info!(times = n, ahead, lists, apart, "late water: lists that go ahead of the wait for the simulation, if apart");
    }
}

/// Says once in a while what the lists share that keeps the title's order.
pub(crate) fn shares(shared: &[(usize, String)]) {
    use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
    static SEEN: AtomicU64 = AtomicU64::new(0);
    if SEEN.fetch_add(1, Relaxed) % 512 < 2 {
        tracing::info!("late water: shared, the title's order kept from there on: {shared:?}");
    }
}

/// What a program makes of the list that runs it; 0: nothing.
pub(crate) fn role(name: Option<&str>) -> u8 {
    match name {
        Some(n) if on() && n.starts_with("CS_CompositeSimDataIntoOutputTexture") => READS_WATER,
        _ => 0,
    }
}

/// Whether a copy back of a texture the card never compresses is no reason for a list that only
/// reads it to wait (`crate::host`'s `meet`): `LARP_STILL_BACK=1`. The copy takes the texture from
/// a layout it is read in to the copy's and back; for a texture made for unordered access that
/// changes nothing on GFX8 (its images with storage use have neither DCC nor CMASK), and two
/// queues may read it at once.
pub(crate) fn still() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("LARP_STILL_BACK").is_some_and(|v| v == "1"))
}
