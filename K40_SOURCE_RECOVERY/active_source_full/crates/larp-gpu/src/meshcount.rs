//! acontese-amdlegacy, diagnostic (`LARP_MESH_COUNT=1`; runtime only, in the warm
//! manifest's `RUNTIME_ONLY`): how many of the primitive slots the emulated mesh draws
//! launch hold a primitive. The pull draw launches `primitives * 3` vertices for every
//! group, whether its slots hold primitives or not (`larp_shader::emit::mesh_pull`); the
//! compute form starts every slot culled and its lanes overwrite the ones the program
//! exports. About every two seconds the index dwords of the groups of one batch's direct
//! parts (at most [`SAMPLE_GROUPS`]) are copied behind its draws into a read-back buffer,
//! and counted once the list has run (`crate::host` `read_backs`). Nothing drawn changes;
//! a sampled batch costs two transitions of the blocks' buffer and its copies.

use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_SAMPLE_DESC;

use crate::host::HostList;

/// Groups one sample copies at most.
const SAMPLE_GROUPS: u32 = 1024;
/// Primitive slots of a group at most (`MeshLayout::primitives`: at most the lanes, 128).
const SLOTS: u32 = 256;
/// Samples summed into a line.
const LINE_SAMPLES: u32 = 15;
/// Between two samples.
const EVERY: Duration = Duration::from_secs(2);
/// A sample whose list has not landed by then is given up (its list was dropped).
const LOST_AFTER: Duration = Duration::from_secs(10);

pub(crate) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("LARP_MESH_COUNT").is_ok_and(|v| v.trim() == "1");
        if on {
            tracing::info!("mesh emulation: primitive slots counted now and then (LARP_MESH_COUNT, diagnostic)");
        }
        on
    })
}

/// A direct part of a batch: where its blocks begin in the blocks' buffer, its groups,
/// the primitive slots of a group and the bytes of a group's block.
pub(crate) struct Part {
    pub(crate) offset: u64,
    pub(crate) groups: u32,
    pub(crate) slots: u32,
    pub(crate) group_bytes: u32,
}

struct Back {
    buffer: ID3D12Resource,
    at: *const u32,
}

// SAFETY: D3D12 resources are free-threaded; the pointer is into the mapped buffer the
// struct owns, which lives as long as the process.
unsafe impl Send for Back {}
unsafe impl Sync for Back {}

fn back() -> Option<&'static Back> {
    static MADE: OnceLock<Option<Back>> = OnceLock::new();
    MADE.get_or_init(|| {
        let device = &crate::host::host()?.device;
        let heap = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_READBACK, ..Default::default() };
        let desc = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
            Width: u64::from(SAMPLE_GROUPS * SLOTS * 4),
            Height: 1,
            DepthOrArraySize: 1,
            MipLevels: 1,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
            ..Default::default()
        };
        let mut buffer: Option<ID3D12Resource> = None;
        let mut at = std::ptr::null_mut();
        // SAFETY: plain object creation; a read-back buffer may stay mapped.
        unsafe {
            device
                .CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, D3D12_RESOURCE_STATE_COPY_DEST, None, &mut buffer)
                .ok()?;
            buffer.as_ref()?.Map(0, None, Some(&mut at)).ok()?;
        }
        let buffer = buffer?;
        crate::hostmem::committed(crate::hostmem::Pool::Diagnostics, &heap, &buffer);
        Some(Back { buffer, at: at.cast_const().cast() })
    })
    .as_ref()
}

/// One group's primitive slots, counted.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Group {
    slots: u32,
    /// Slots holding a primitive (not [`larp_shader::emit::MESH_CULLED`]).
    live: u32,
    /// Culled slots past the last live one (all of them when none is live).
    tail: u32,
    /// Distinct vertices the live primitives' corners name.
    vertices: u32,
}

fn count(words: &[u32]) -> Group {
    let mut seen = [0u64; 16];
    let (mut live, mut last) = (0u32, None);
    for (n, &w) in words.iter().enumerate() {
        if w & larp_shader::emit::MESH_CULLED != 0 {
            continue;
        }
        live += 1;
        last = Some(n as u32);
        for corner in 0..3 {
            let i = (w >> (10 * corner)) & 0x3ff;
            seen[(i >> 6) as usize] |= 1 << (i & 63);
        }
    }
    let slots = words.len() as u32;
    Group {
        slots,
        live,
        tail: last.map_or(slots, |l| slots - 1 - l),
        vertices: seen.iter().map(|b| b.count_ones()).sum(),
    }
}

#[derive(Default)]
struct Sums {
    samples: u32,
    lost: u32,
    direct: u64,
    indirect: u64,
    groups: u64,
    empty: u64,
    slots: u64,
    live: u64,
    tail: u64,
    vertices: u64,
}

impl Sums {
    fn add(&mut self, g: Group) {
        self.groups += 1;
        self.empty += u64::from(g.live == 0);
        self.slots += u64::from(g.slots);
        self.live += u64::from(g.live);
        self.tail += u64::from(g.tail);
        self.vertices += u64::from(g.vertices);
    }

    fn line(&self) {
        let pct = |n: u64, of: u64| 100.0 * n as f64 / of.max(1) as f64;
        let culled = self.slots - self.live - self.tail;
        tracing::info!(
            "mesh emulation (LARP_MESH_COUNT): {} groups sampled in {} batches ({} direct parts; {} indirect parts \
             not sampled; {} samples lost): of {} primitive slots drawn ({} vertices launched), {} hold a primitive \
             ({:.1}%), {} are empty past each group's last primitive ({:.1}%), {} culled among them ({:.1}%); groups \
             with none {} ({:.1}%); the primitives' corners on {} distinct vertices ({:.2} a primitive)",
            self.groups,
            self.samples,
            self.direct,
            self.indirect,
            self.lost,
            self.slots,
            self.slots * 3,
            self.live,
            pct(self.live, self.slots),
            self.tail,
            pct(self.tail, self.slots),
            culled,
            pct(culled, self.slots),
            self.empty,
            pct(self.empty, self.groups),
            self.vertices,
            self.vertices as f64 / self.live.max(1) as f64,
        );
    }
}

struct Pending {
    list: u64,
    since: Instant,
    /// Each sampled group: its first dword in the read-back buffer and its slots.
    groups: Vec<(u32, u32)>,
}

#[derive(Default)]
struct State {
    pending: Option<Pending>,
    next: Option<Instant>,
    sums: Sums,
}

fn state() -> std::sync::MutexGuard<'static, Option<State>> {
    static STATE: Mutex<Option<State>> = Mutex::new(None);
    STATE.lock().unwrap_or_else(|e| e.into_inner())
}

/// Whether the batch about to run is sampled ([`sample`]).
pub(crate) fn due() -> bool {
    if !on() {
        return false;
    }
    let mut st = state();
    let s = st.get_or_insert_with(State::default);
    if s.pending.as_ref().is_some_and(|p| p.since.elapsed() > LOST_AFTER) {
        s.pending = None;
        s.sums.lost += 1;
    }
    s.pending.is_none() && s.next.is_none_or(|t| Instant::now() >= t)
}

/// Behind a batch's draws on `list`: the index dwords of `parts`' groups copied out of
/// `bank`, the blocks' buffer (in the unordered-access state on the list). `indirect`:
/// the batch's indirect parts, whose groups the host does not know.
pub(crate) fn sample(list: &HostList, bank: &ID3D12Resource, parts: &[Part], indirect: u32) {
    let Some(back) = back() else { return };
    let mut st = state();
    let s = st.get_or_insert_with(State::default);
    if s.pending.is_some() {
        return;
    }
    s.next = Some(Instant::now() + EVERY);
    s.sums.direct += parts.len() as u64;
    s.sums.indirect += u64::from(indirect);
    if parts.iter().all(|p| p.groups == 0) {
        return;
    }
    let l = &list.list;
    let mut groups = Vec::new();
    crate::cardzones::own(list, "mesh emulation: slots counted (LARP_MESH_COUNT)");
    // SAFETY: an open list; the blocks' buffer and the read-back buffer live as long as
    // the process; every copy is inside both (a part's groups are inside the bank, a
    // group's slots inside its block, `taken` below SAMPLE_GROUPS).
    unsafe {
        l.ResourceBarrier(&[crate::host::transition(
            bank,
            D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
            D3D12_RESOURCE_STATE_COPY_SOURCE,
        )]);
        let mut taken = 0u32;
        'parts: for p in parts {
            let slots = p.slots.min(SLOTS);
            for g in 0..p.groups {
                if taken == SAMPLE_GROUPS {
                    break 'parts;
                }
                let from = p.offset + u64::from(g) * u64::from(p.group_bytes);
                l.CopyBufferRegion(&back.buffer, u64::from(taken * SLOTS * 4), bank, from, u64::from(slots * 4));
                groups.push((taken * SLOTS, slots));
                taken += 1;
            }
        }
        l.ResourceBarrier(&[crate::host::transition(
            bank,
            D3D12_RESOURCE_STATE_COPY_SOURCE,
            D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
        )]);
    }
    s.pending = Some(Pending { list: list.id(), since: Instant::now(), groups });
}

/// The host list numbered `list` ([`HostList::id`]) has run: its sample, if it took one,
/// counted.
pub(crate) fn landed(list: u64) {
    if !on() {
        return;
    }
    let mut st = state();
    let Some(s) = st.as_mut() else { return };
    if s.pending.as_ref().is_none_or(|p| p.list != list) {
        return;
    }
    let Some(p) = s.pending.take() else { return };
    let Some(back) = back() else { return };
    for &(first, slots) in &p.groups {
        // SAFETY: the mapped read-back buffer, written by the list that has run;
        // `first + slots` is inside it.
        let words = unsafe { std::slice::from_raw_parts(back.at.add(first as usize), slots as usize) };
        s.sums.add(count(words));
    }
    s.sums.samples += 1;
    if s.sums.samples >= LINE_SAMPLES {
        s.sums.line();
        s.sums = Sums::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CULLED: u32 = larp_shader::emit::MESH_CULLED;

    fn tri(a: u32, b: u32, c: u32) -> u32 {
        a | (b << 10) | (c << 20)
    }

    #[test]
    fn a_group_counts_its_live_slots_the_empty_tail_and_the_distinct_vertices() {
        let words = [tri(0, 1, 2), CULLED, tri(2, 1, 3), CULLED, CULLED, CULLED];
        assert_eq!(count(&words), Group { slots: 6, live: 2, tail: 3, vertices: 4 });
    }

    #[test]
    fn a_group_with_no_primitive_is_all_tail() {
        assert_eq!(count(&[CULLED; 4]), Group { slots: 4, live: 0, tail: 4, vertices: 0 });
    }

    #[test]
    fn vertex_indices_up_to_1023_are_told_apart() {
        let words = [tri(1023, 64, 0), tri(1023, 63, 0)];
        assert_eq!(count(&words), Group { slots: 2, live: 2, tail: 0, vertices: 4 });
    }
}
