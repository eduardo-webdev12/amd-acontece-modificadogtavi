//! acontese-amdlegacy (16/12/2026): `LARP_RT_CENSUS=1`, a census of the hits' shading of the
//! title's ray tracing (`CS_RaytracingResolve`, `crate::rtneutral::is_shading`), off by default.
//!
//! What it answers, at `LARP_RT_SKIP_DEAD=0`: whether an indirect dispatch of those programs asks
//! for any thread group (the record as the GPU reads it, noted by a dispatch of ours right before
//! it), and which other programs of the frame view the buffers those programs would write. If no
//! group is asked, leaving them out (level 6) writes nothing less than running them. The first
//! stage and `CS_RayMiss` are counted too: they are the check that the census sees groups.
//!
//! Sampled: two frames in [`PERIOD`] of the world's. It changes no resource of the title's.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};

use windows::Win32::Graphics::Direct3D::Fxc::D3DCompile;
use windows::Win32::Graphics::Direct3D::ID3DBlob;
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_UNKNOWN, DXGI_SAMPLE_DESC};
use windows::core::s;

use crate::host::{HostList, host};

const PERIOD: u64 = 120;
/// When, in a period, the records of its sampled frames are read: their lists ended long before.
const READ_AT: u64 = 60;
/// Records the ring holds (16 bytes each): far more than two frames make.
const SLOTS: u32 = 1 << 16;
const EMPTY: u32 = u32::MAX;

pub(crate) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var("LARP_RT_CENSUS").is_ok_and(|v| v.trim() == "1"))
}

/// Whether this frame is sampled.
pub(crate) fn now() -> bool {
    if !on() {
        return false;
    }
    let frame = crate::cardzones::world_frame();
    if frame >= 180 && frame % PERIOD == READ_AT {
        report(frame);
    }
    frame >= 180 && frame % PERIOD < 2
}

/// The title's name of a program, found once (its container is searched for it).
pub(crate) fn name_of(shader: &crate::pipeline::Shader) -> &'static str {
    static NAMES: Mutex<Option<HashMap<String, &'static str>>> = Mutex::new(None);
    let mut names = NAMES.lock().unwrap_or_else(|e| e.into_inner());
    let names = names.get_or_insert_with(HashMap::new);
    if let Some(name) = names.get(&shader.hash) {
        return name;
    }
    // (As many as the title has programs, for a diagnostic run.)
    let name: &'static str =
        Box::leak(format!("{} [{}]", shader.title_name().unwrap_or("no name"), shader.stage).into_boxed_str());
    names.insert(shader.hash.clone(), name);
    name
}

/// The family of a counted program: its title name up to the family's hash.
pub(crate) fn family(name: &str) -> Option<&str> {
    let counted = name.contains("CS_RaytracingResolve") || name.contains("CS_RayMiss");
    counted.then(|| name.split("_Wrapped").next().unwrap_or(name))
}

const SOURCE: &str = r#"
cbuffer C : register(b0) { uint at; uint slot; uint tag; };
ByteAddressBuffer src : register(t0);
RWByteAddressBuffer ring : register(u0);
[numthreads(1, 1, 1)]
void main() { ring.Store4(slot * 16u, uint4(src.Load3(at), tag)); }
"#;

struct Pass {
    root: ID3D12RootSignature,
    pso: ID3D12PipelineState,
    ring: ID3D12Resource,
    data: *mut [u32; 4],
}
// SAFETY: D3D12 objects are free-threaded; the mapped memory lives as long as `ring`, and is read
// and reset only under `STATE`.
unsafe impl Send for Pass {}
// SAFETY: as above.
unsafe impl Sync for Pass {}

fn pass() -> Option<&'static Pass> {
    static PASS: OnceLock<Option<Pass>> = OnceLock::new();
    PASS.get_or_init(|| match make() {
        Ok(p) => {
            tracing::info!("ray tracing census: on (LARP_RT_CENSUS)");
            Some(p)
        }
        Err(e) => {
            tracing::warn!(error = %e, "ray tracing census: not made");
            None
        }
    })
    .as_ref()
}

fn make() -> windows::core::Result<Pass> {
    let device = &host().ok_or_else(windows::core::Error::empty)?.device;
    let mut code: Option<ID3DBlob> = None;
    // SAFETY: the source and names live through the call; out pointers ours.
    unsafe {
        D3DCompile(
            SOURCE.as_ptr().cast(), SOURCE.len(), s!("rtcensus"), None, None, s!("main"), s!("cs_5_1"), 0, 0,
            &mut code, None,
        )?;
    }
    let code = code.ok_or_else(windows::core::Error::empty)?;
    let root = crate::host::root_signature_from_params(
        device,
        &[
            crate::host::root_param_constants(0, 3),
            crate::host::root_param_descriptor(D3D12_ROOT_PARAMETER_TYPE_SRV, 0),
            crate::host::root_param_descriptor(D3D12_ROOT_PARAMETER_TYPE_UAV, 0),
        ],
    )?;
    let heap = D3D12_HEAP_PROPERTIES {
        Type: D3D12_HEAP_TYPE_CUSTOM,
        CPUPageProperty: D3D12_CPU_PAGE_PROPERTY_WRITE_BACK,
        MemoryPoolPreference: D3D12_MEMORY_POOL_L0,
        ..Default::default()
    };
    let desc = D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
        Width: u64::from(SLOTS) * 16,
        Height: 1,
        DepthOrArraySize: 1,
        MipLevels: 1,
        Format: DXGI_FORMAT_UNKNOWN,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
        Flags: D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
        ..Default::default()
    };
    let mut ring: Option<ID3D12Resource> = None;
    let mut data: *mut std::ffi::c_void = std::ptr::null_mut();
    // SAFETY: plain creation from descriptions that live through the calls; the mapping holds
    // `SLOTS` records.
    unsafe {
        let bytes = std::slice::from_raw_parts(code.GetBufferPointer().cast::<u8>(), code.GetBufferSize());
        let pso = device.CreateComputePipelineState(&D3D12_COMPUTE_PIPELINE_STATE_DESC {
            pRootSignature: std::mem::transmute_copy(&root),
            CS: D3D12_SHADER_BYTECODE { pShaderBytecode: bytes.as_ptr().cast(), BytecodeLength: bytes.len() },
            ..Default::default()
        })?;
        device.CreateCommittedResource(
            &heap, D3D12_HEAP_FLAG_NONE, &desc, D3D12_RESOURCE_STATE_COMMON, None, &mut ring,
        )?;
        let ring = ring.ok_or_else(windows::core::Error::empty)?;
        ring.Map(0, None, Some(&mut data))?;
        let data = data.cast::<[u32; 4]>();
        for i in 0..SLOTS as usize {
            data.add(i).write_volatile([EMPTY; 4]);
        }
        Ok(Pass { root, pso, ring, data })
    }
}

#[derive(Default)]
struct Tally {
    recorded: u64,
    unread: u64,
    with_groups: u64,
    groups: u64,
    most: u64,
    /// Executions asked for (each may hold more than one record), the most records one could run,
    /// those whose number of records the GPU counts, and dispatches made directly, with groups.
    executions: u64,
    most_records: u64,
    counted: u64,
    direct: u64,
    direct_with_groups: u64,
}

#[derive(Default)]
struct State {
    names: Vec<String>,
    index: HashMap<String, u32>,
    tally: Vec<Tally>,
    /// Records of ours not read yet: slot and family.
    waiting: Vec<(u32, u32)>,
    /// Buffers the shading's tables view unordered: start, end, "family+offset".
    written: Vec<(u64, u64, String)>,
    /// What was said of them: program, how, whose.
    said: HashMap<String, u64>,
}
static STATE: Mutex<Option<State>> = Mutex::new(None);
static NEXT: AtomicU32 = AtomicU32::new(0);
static REPORTED: AtomicU64 = AtomicU64::new(0);

impl State {
    fn tag(&mut self, family: &str) -> u32 {
        if let Some(&t) = self.index.get(family) {
            return t;
        }
        let t = self.names.len() as u32;
        self.names.push(family.to_owned());
        self.tally.push(Tally::default());
        self.index.insert(family.to_owned(), t);
        t
    }
}

/// A direct dispatch of `name`, of `groups`.
pub(crate) fn direct(name: &str, groups: [u32; 3]) {
    let Some(family) = family(name) else { return };
    let mut state = STATE.lock().unwrap_or_else(|e| e.into_inner());
    let state = state.get_or_insert_with(State::default);
    let t = state.tag(family) as usize;
    state.tally[t].direct += 1;
    state.tally[t].direct_with_groups += u64::from(!groups.contains(&0));
}

/// Before an indirect execution of `name` of up to `max` records `stride` bytes apart at `src`:
/// every record's groups noted (as many as `max`, whatever number the GPU then counts, `counted`).
/// True if any was: the list's compute root signature and pipeline are then ours.
pub(crate) fn count(
    list: &HostList,
    name: &str,
    (src, offset): (&ID3D12Resource, u64),
    (max, stride, counted): (u32, u32, bool),
) -> bool {
    let Some(family) = family(name) else { return false };
    {
        let mut state = STATE.lock().unwrap_or_else(|e| e.into_inner());
        let state = state.get_or_insert_with(State::default);
        let t = state.tag(family) as usize;
        let t = &mut state.tally[t];
        t.executions += 1;
        t.most_records = t.most_records.max(u64::from(max));
        t.counted += u64::from(counted);
    }
    let mut any = false;
    for i in 0..max.min(256) {
        any |= record(list, name, (src, offset + u64::from(i) * u64::from(stride)));
    }
    any
}

/// One record's three words noted by a dispatch of ours.
fn record(list: &HostList, name: &str, (src, offset): (&ID3D12Resource, u64)) -> bool {
    let Some(family) = family(name) else { return false };
    let Some(p) = pass() else { return false };
    // SAFETY: a live buffer.
    let base = unsafe { src.GetGPUVirtualAddress() };
    if !base.is_multiple_of(4) || !offset.is_multiple_of(4) {
        return false;
    }
    let slot = NEXT.fetch_add(1, Relaxed) % SLOTS;
    let tag = {
        let mut state = STATE.lock().unwrap_or_else(|e| e.into_inner());
        let state = state.get_or_insert_with(State::default);
        let tag = state.tag(family);
        state.waiting.push((slot, tag));
        tag
    };
    let order = D3D12_GLOBAL_BARRIER {
        SyncBefore: D3D12_BARRIER_SYNC_ALL,
        SyncAfter: D3D12_BARRIER_SYNC_ALL,
        AccessBefore: D3D12_BARRIER_ACCESS_COMMON,
        AccessAfter: D3D12_BARRIER_ACCESS_COMMON,
    };
    let group = D3D12_BARRIER_GROUP {
        Type: D3D12_BARRIER_TYPE_GLOBAL,
        NumBarriers: 1,
        Anonymous: D3D12_BARRIER_GROUP_0 { pGlobalBarriers: &order },
    };
    let constants = [0u32, slot, tag];
    // SAFETY: an open list; our root signature and pipeline; live buffers; the barrier outlives the
    // call.
    unsafe {
        list.list7.Barrier(&[group]);
        let l = &list.list;
        l.SetComputeRootSignature(&p.root);
        l.SetPipelineState(&p.pso);
        l.SetComputeRoot32BitConstants(0, 3, constants.as_ptr().cast(), 0);
        l.SetComputeRootShaderResourceView(1, base + offset);
        l.SetComputeRootUnorderedAccessView(2, p.ring.GetGPUVirtualAddress());
        l.Dispatch(1, 1, 1);
    }
    list.must_run();
    true
}

/// A buffer `name` views in a table (`at`, the dwords in it) or a root view: `unordered`, for
/// writing or atomics. The shading's unordered ones are kept; any other program's view that meets
/// one of those is said, once each.
pub(crate) fn view(name: &str, shading: bool, unordered: bool, at: u32, (start, len): (u64, u64)) {
    let end = start.saturating_add(len.max(1));
    let mut state = STATE.lock().unwrap_or_else(|e| e.into_inner());
    let state = state.get_or_insert_with(State::default);
    if shading {
        if unordered && !state.written.iter().any(|w| w.0 == start && w.1 == end) && state.written.len() < 512 {
            let whose = format!("{}+{at}", family(name).unwrap_or(name));
            tracing::info!(whose, start = format_args!("{start:#x}"), bytes = end - start, "ray tracing census: a buffer of the hits' shading");
            state.written.push((start, end, whose));
        }
        return;
    }
    for (from, to, whose) in &state.written {
        if start < *to && *from < end {
            let key = format!("{name} | {} +{at} | {whose}", if unordered { "UAV" } else { "SRV" });
            let n = state.said.entry(key.clone()).or_insert(0);
            *n += 1;
            if *n == 1 && state.said.len() <= 4096 {
                tracing::info!(program = key, "ray tracing census: views a buffer of the hits' shading");
            }
        }
    }
}

fn report(frame: u64) {
    if REPORTED.swap(frame, Relaxed) == frame {
        return;
    }
    let Some(p) = pass() else { return };
    let mut state = STATE.lock().unwrap_or_else(|e| e.into_inner());
    let Some(state) = state.as_mut() else { return };
    for (slot, tag) in std::mem::take(&mut state.waiting) {
        let t = &mut state.tally[tag as usize];
        t.recorded += 1;
        // SAFETY: a slot of the mapped ring, whose writer ended frames ago (if not, it still holds
        // the mark, and is counted as unread).
        let words = unsafe {
            let at = p.data.add(slot as usize);
            let words = at.read_volatile();
            at.write_volatile([EMPTY; 4]);
            words
        };
        if words[3] != tag {
            t.unread += 1;
            continue;
        }
        let groups = u64::from(words[0]) * u64::from(words[1]) * u64::from(words[2]);
        t.with_groups += u64::from(groups != 0);
        t.groups += groups;
        t.most = t.most.max(groups);
    }
    for (name, t) in state.names.iter().zip(&state.tally) {
        tracing::info!(
            frame, name, recorded = t.recorded, unread = t.unread, with_groups = t.with_groups, groups = t.groups,
            most = t.most, executions = t.executions, most_records = t.most_records, counted = t.counted,
            direct = t.direct, direct_with_groups = t.direct_with_groups, "ray tracing census: groups asked since the start"
        );
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn counts_the_shading_the_first_stage_and_the_misses() {
        assert_eq!(super::family("CS_RaytracingResolve_ae7b7f3c_Wrapped"), Some("CS_RaytracingResolve_ae7b7f3c"));
        assert_eq!(super::family("CS_RayMiss_de6b91a6_Wrapped"), Some("CS_RayMiss_de6b91a6"));
        assert_eq!(super::family("CS_RaytraceVBuffer_Voxels_82fa8a29_Wrapped"), None);
    }
}
