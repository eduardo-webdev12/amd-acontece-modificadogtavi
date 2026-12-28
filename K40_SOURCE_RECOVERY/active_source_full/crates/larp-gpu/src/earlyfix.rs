//! acontese-amdlegacy: what keeps the fog's picture the title's own when its march goes ahead of
//! the light (`crate::early`). Two things it reads are not there yet at that place:
//!
//! - **the scene's depth with the water's surface in it**: the title draws it in with the water's
//!   light, much later, but its value is the surface's depth image wherever that is not 0, and
//!   that image is done before any light. Ahead of the program that masks the diffusion the
//!   depth under the water is kept and the surface's put in its place; behind the last program
//!   that reads it, it is put back. (In the title's order this changes nothing.)
//! - **the brightness behind each ray**, of the picture's light. The march adds it at its very
//!   end, for the local lights' threshold alone: `fog + through * behind`. It is worked out again
//!   ahead of the local lights, from what the march left and the picture as it is by then.

use std::sync::{Arc, Mutex, OnceLock};

use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::core::s;

use crate::host::{HostList, host};
use crate::resource::HostTexture;

/// What a program is to this module (its plain name); 0: nothing.
pub(crate) const MASK: u8 = 1;
pub(crate) const FAR: u8 = 2;
pub(crate) const MARCHED: u8 = 3;
pub(crate) const LIGHTS: u8 = 4;

pub(crate) fn step(name: &str) -> u8 {
    match name {
        _ if !crate::early::on() => 0,
        "CS_GenerateDiffusionMask" => MASK,
        "CS_DownsampleFarDistanceTargetDepth" => FAR,
        n if n.starts_with("CS_Gather_Classified_") => MARCHED,
        n if n.starts_with("CS_GatherRaymarchedLocalLightsClassified") => LIGHTS,
        _ => 0,
    }
}

/// `LARP_FOG_EARLY_EXACT=0` leaves it out (to measure what it costs and what it changes).
fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| !std::env::var("LARP_FOG_EARLY_EXACT").is_ok_and(|v| v == "0")) && (crate::early::now() || crate::livre::fog(8))
}

/// A title texture with its host copy.
pub(crate) type Bound = (usize, Arc<HostTexture>);

/// What a title list holds of it between its programs.
#[derive(Default)]
pub(crate) struct Held {
    /// The depth that has the water's surface in it now, the surface, what was under it.
    water: Option<(Bound, Bound, ID3D12Resource)>,
    /// What the march writes: the light, what passes through, the brightness.
    marched: Option<[Bound; 3]>,
}

impl Held {
    pub(crate) fn empty(&self) -> bool {
        self.water.is_none() && self.marched.is_none()
    }

    pub(crate) fn marched(&mut self, find: impl FnOnce() -> Option<[Bound; 3]>) {
        if self.marched.is_none() && on() {
            self.marched = find();
        }
    }
}

/// The host copies (by address) this module sees to itself: the scene's depth, the water's surface
/// (the title draws the foam against it, only testing), the picture's light.
static SEEN_TO: [std::sync::atomic::AtomicUsize; 3] = [const { std::sync::atomic::AtomicUsize::new(0) }; 3];

fn see_to(k: usize, t: &Bound) {
    SEEN_TO[k].store(Arc::as_ptr(&t.1) as usize, std::sync::atomic::Ordering::Relaxed);
}

pub(crate) fn seen_to() -> [usize; 3] {
    std::array::from_fn(|k| SEEN_TO[k].load(std::sync::atomic::Ordering::Relaxed))
}

/// The picture's light and the size of the image between it and the rays, as last seen.
static PICTURE: Mutex<Option<(Bound, [u32; 2])>> = Mutex::new(None);

pub(crate) fn picture(find: impl FnOnce() -> Option<(Bound, [u32; 2])>) {
    if on() && let Some(p) = find() {
        see_to(2, &p.0);
        *PICTURE.lock().unwrap_or_else(|e| e.into_inner()) = Some(p);
    }
}

const SOURCE: &str = r#"
#ifdef KEEP
Texture2D<float> depth : register(t0);
RWTexture2D<float> under : register(u0);
[numthreads(8, 8, 1)]
void keep(uint3 p : SV_DispatchThreadID) { under[p.xy] = depth[p.xy]; }
#endif
#ifdef DRAW
Texture2D<float> surface : register(t0);
Texture2D<float> under : register(t1);
float4 corner(uint i : SV_VertexID) : SV_Position {
    return float4(i == 1 ? 3.0 : -1.0, i == 2 ? 3.0 : -1.0, 0.0, 1.0);
}
float put(float4 at : SV_Position) : SV_Depth {
    float d = surface[uint2(at.xy)];
    if (d == 0.0) discard;
    return d;
}
float back(float4 at : SV_Position) : SV_Depth {
    if (surface[uint2(at.xy)] == 0.0) discard;
    return under[uint2(at.xy)];
}
#endif
#ifdef BRIGHT
cbuffer C : register(b0) { uint2 between; };
Texture2D<float4> picture : register(t0);
Texture2D<float4> light : register(t1);
Texture2D<float4> through : register(t2);
RWTexture2D<float> bright : register(u0);
float most(float3 c) { return max(c.r, max(c.g, c.b)); }
[numthreads(8, 8, 1)]
void behind(uint3 p : SV_DispatchThreadID) {
    uint2 rays, size;
    bright.GetDimensions(rays.x, rays.y);
    picture.GetDimensions(size.x, size.y);
    if (any(p.xy >= rays)) return;
    // The title takes the most of four texels of an image between the two, each the most of the
    // four of the picture around its middle.
    float b = 0.0;
    for (uint i = 0; i < 4; i++) {
        uint2 h = min(p.xy * 2 + uint2(i & 1, i >> 1), between - 1);
        int2 at = int2(floor((float2(h) + 0.5) / float2(between) * float2(size) - 0.5));
        for (uint k = 0; k < 4; k++)
            b = max(b, most(picture[uint2(clamp(at + int2(k & 1, k >> 1), 0, int2(size) - 1))].rgb));
    }
    float3 l = light[p.xy].rgb;
    bright[p.xy] = l.g * 0.7154 + l.r * 0.2125 + l.b * 0.0721 + b * most(through[p.xy].rgb);
}
#endif
"#;

const TABLE: u32 = 4;
const VIEWS: u32 = TABLE * 128;

struct Pass {
    root: ID3D12RootSignature,
    keep: ID3D12PipelineState,
    put: ID3D12PipelineState,
    back: ID3D12PipelineState,
    bright: ID3D12PipelineState,
    views: ID3D12DescriptorHeap,
    cpu: usize,
    gpu: u64,
    step: u32,
    next: std::sync::atomic::AtomicU32,
}

fn make(device: &ID3D12Device) -> windows::core::Result<Pass> {
    let source = |part: &str| format!("#define {part}\n{SOURCE}");
    let code = |bytes: &[u8]| D3D12_SHADER_BYTECODE { pShaderBytecode: bytes.as_ptr().cast(), BytecodeLength: bytes.len() };
    let range = |kind, count, at| D3D12_DESCRIPTOR_RANGE {
        RangeType: kind,
        NumDescriptors: count,
        BaseShaderRegister: 0,
        RegisterSpace: 0,
        OffsetInDescriptorsFromTableStart: at,
    };
    let ranges = [range(D3D12_DESCRIPTOR_RANGE_TYPE_SRV, 3, 0), range(D3D12_DESCRIPTOR_RANGE_TYPE_UAV, 1, 3)];
    let params = [
        D3D12_ROOT_PARAMETER {
            ParameterType: D3D12_ROOT_PARAMETER_TYPE_DESCRIPTOR_TABLE,
            Anonymous: D3D12_ROOT_PARAMETER_0 {
                DescriptorTable: D3D12_ROOT_DESCRIPTOR_TABLE { NumDescriptorRanges: 2, pDescriptorRanges: ranges.as_ptr() },
            },
            ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
        },
        D3D12_ROOT_PARAMETER {
            ParameterType: D3D12_ROOT_PARAMETER_TYPE_32BIT_CONSTANTS,
            Anonymous: D3D12_ROOT_PARAMETER_0 {
                Constants: D3D12_ROOT_CONSTANTS { ShaderRegister: 0, RegisterSpace: 0, Num32BitValues: 2 },
            },
            ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
        },
    ];
    let root = crate::host::root_signature_from_params(device, &params)?;
    let compute = |part: &str, entry| -> windows::core::Result<ID3D12PipelineState> {
        let cs = crate::host::compile(&source(part), entry, s!("cs_5_1"))?;
        // SAFETY: live objects and code.
        unsafe {
            device.CreateComputePipelineState(&D3D12_COMPUTE_PIPELINE_STATE_DESC {
                pRootSignature: std::mem::transmute_copy(&root),
                CS: code(&cs),
                ..Default::default()
            })
        }
    };
    let draw = |entry| -> windows::core::Result<ID3D12PipelineState> {
        let vs = crate::host::compile(&source("DRAW"), s!("corner"), s!("vs_5_1"))?;
        let ps = crate::host::compile(&source("DRAW"), entry, s!("ps_5_1"))?;
        // SAFETY: live objects and code.
        unsafe {
            device.CreateGraphicsPipelineState(&D3D12_GRAPHICS_PIPELINE_STATE_DESC {
                pRootSignature: std::mem::transmute_copy(&root),
                VS: code(&vs),
                PS: code(&ps),
                SampleMask: u32::MAX,
                RasterizerState: D3D12_RASTERIZER_DESC {
                    FillMode: D3D12_FILL_MODE_SOLID,
                    CullMode: D3D12_CULL_MODE_NONE,
                    DepthClipEnable: true.into(),
                    ..Default::default()
                },
                DepthStencilState: D3D12_DEPTH_STENCIL_DESC {
                    DepthEnable: true.into(),
                    DepthWriteMask: D3D12_DEPTH_WRITE_MASK_ALL,
                    DepthFunc: D3D12_COMPARISON_FUNC_ALWAYS,
                    ..Default::default()
                },
                PrimitiveTopologyType: D3D12_PRIMITIVE_TOPOLOGY_TYPE_TRIANGLE,
                DSVFormat: DXGI_FORMAT_D32_FLOAT_S8X24_UINT,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                ..Default::default()
            })
        }
    };
    let kind = D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV;
    // SAFETY: plain creations and queries.
    unsafe {
        let views: ID3D12DescriptorHeap = device.CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
            Type: kind,
            NumDescriptors: VIEWS,
            Flags: D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE,
            NodeMask: 0,
        })?;
        Ok(Pass {
            keep: compute("KEEP", s!("keep"))?,
            bright: compute("BRIGHT", s!("behind"))?,
            put: draw(s!("put"))?,
            back: draw(s!("back"))?,
            root,
            cpu: views.GetCPUDescriptorHandleForHeapStart().ptr,
            gpu: views.GetGPUDescriptorHandleForHeapStart().ptr,
            step: device.GetDescriptorHandleIncrementSize(kind),
            views,
            next: Default::default(),
        })
    }
}

/// The passes, made by a thread of ours; `None` until they are (as `crate::ambient`'s).
fn pass() -> Option<&'static Pass> {
    static PASS: OnceLock<Option<Pass>> = OnceLock::new();
    static ASKED: std::sync::Once = std::sync::Once::new();
    ASKED.call_once(|| {
        let _ = std::thread::Builder::new().name("larp-fogfix".into()).spawn(|| {
            PASS.get_or_init(|| {
                make(&host()?.device).inspect_err(|e| tracing::warn!(error = %e, "early fog: no passes of its own")).ok()
            });
            tracing::info!("early fog: the passes that keep its picture are made");
        });
    });
    PASS.get()?.as_ref()
}

/// Whether they are ready: until then the fog stays in the title's place.
pub(crate) fn ready() -> bool {
    pass().is_some()
}

/// The image the depth under the water is kept in.
fn under(size: [u32; 2]) -> Option<ID3D12Resource> {
    static UNDER: Mutex<Option<([u32; 2], ID3D12Resource)>> = Mutex::new(None);
    let mut kept = UNDER.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((_, r)) = kept.as_ref().filter(|k| k.0 == size) {
        return Some(r.clone());
    }
    let desc = D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
        Width: u64::from(size[0]),
        Height: size[1],
        DepthOrArraySize: 1,
        MipLevels: 1,
        Format: DXGI_FORMAT_R32_FLOAT,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Flags: D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
        ..Default::default()
    };
    let heap = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() };
    let mut made: Option<ID3D12Resource> = None;
    // SAFETY: a plain creation.
    unsafe {
        host()?
            .device
            .CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, None, &mut made)
            .inspect_err(|e| tracing::warn!(error = %e, "early fog: no image for the depth under the water"))
            .ok()?;
    }
    let made = made?;
    *kept = Some((size, made.clone()));
    Some(made)
}

/// The next table of our heap with those views, set with the heap and the root signature.
fn table(list: &HostList, pass: &Pass, srvs: &[(&ID3D12Resource, DXGI_FORMAT)], uav: Option<(&ID3D12Resource, DXGI_FORMAT)>, compute: bool) -> Option<D3D12_GPU_DESCRIPTOR_HANDLE> {
    let host = host()?;
    let at = pass.next.fetch_add(1, std::sync::atomic::Ordering::Relaxed) % (VIEWS / TABLE) * TABLE;
    let cpu = |k: u32| D3D12_CPU_DESCRIPTOR_HANDLE { ptr: pass.cpu + ((at + k) * pass.step) as usize };
    // SAFETY: slots of our heap, live resources, an open list.
    unsafe {
        for (k, (resource, format)) in srvs.iter().enumerate() {
            let view = D3D12_SHADER_RESOURCE_VIEW_DESC {
                Format: *format,
                ViewDimension: D3D12_SRV_DIMENSION_TEXTURE2D,
                Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
                Anonymous: D3D12_SHADER_RESOURCE_VIEW_DESC_0 {
                    Texture2D: D3D12_TEX2D_SRV { MipLevels: 1, ..Default::default() },
                },
            };
            host.device.CreateShaderResourceView(*resource, Some(&view), cpu(k as u32));
        }
        if let Some((resource, format)) = uav {
            let view = D3D12_UNORDERED_ACCESS_VIEW_DESC {
                Format: format,
                ViewDimension: D3D12_UAV_DIMENSION_TEXTURE2D,
                ..Default::default()
            };
            host.device.CreateUnorderedAccessView(resource, None, Some(&view), cpu(3));
        }
        let gpu = D3D12_GPU_DESCRIPTOR_HANDLE { ptr: pass.gpu + u64::from(at * pass.step) };
        list.list.SetDescriptorHeaps(&[Some(pass.views.clone())]);
        if compute {
            list.list.SetComputeRootSignature(&pass.root);
            list.list.SetComputeRootDescriptorTable(0, gpu);
        } else {
            list.list.SetGraphicsRootSignature(&pass.root);
            list.list.SetGraphicsRootDescriptorTable(0, gpu);
        }
        Some(gpu)
    }
}

/// A view of the scene's `depth` in our heap, which is set on `list`; `None` until it is made.
pub(crate) fn depth_view(list: &HostList, depth: &ID3D12Resource) -> Option<D3D12_GPU_DESCRIPTOR_HANDLE> {
    let pass = pass()?;
    let at = table(list, pass, &[(depth, DXGI_FORMAT_R32_FLOAT_X8X24_TYPELESS)], None, true)?;
    list.keep(depth);
    Some(at)
}

fn wait(list: &HostList) {
    if let Err(e) = crate::barriers::sync_on(&list.list) {
        crate::host::fail(format_args!("early fog: a barrier was not recorded ({e})"));
    }
}

/// Draws into the whole of `depth`.
fn cover(list: &HostList, pass: &Pass, depth: &HostTexture, size: [u32; 2], pipeline: &ID3D12PipelineState) {
    let Some(host) = host() else { return };
    let [write, back] = crate::barriers::depth_written(depth);
    let view = D3D12_DEPTH_STENCIL_VIEW_DESC {
        Format: DXGI_FORMAT_D32_FLOAT_S8X24_UINT,
        ViewDimension: D3D12_DSV_DIMENSION_TEXTURE2D,
        ..Default::default()
    };
    let target = host.dsv(&depth.texture, Some(&view));
    crate::barriers::record_textures(&list.list, &[write]);
    let _ = pass;
    let l = &list.list;
    // SAFETY: an open list with our root signature and views set.
    unsafe {
        l.SetPipelineState(pipeline);
        l.IASetPrimitiveTopology(windows::Win32::Graphics::Direct3D::D3D_PRIMITIVE_TOPOLOGY(4));
        l.OMSetRenderTargets(0, None, false, Some(&target));
        l.RSSetViewports(&[D3D12_VIEWPORT {
            TopLeftX: 0.0,
            TopLeftY: 0.0,
            Width: size[0] as f32,
            Height: size[1] as f32,
            MinDepth: 0.0,
            MaxDepth: 1.0,
        }]);
        l.RSSetScissorRects(&[RECT { left: 0, top: 0, right: size[0] as i32, bottom: size[1] as i32 }]);
        l.DrawInstanced(3, 1, 0, 0);
    }
    crate::barriers::record_textures(&list.list, &[back]);
}

const READ: u32 = 0x40 | 0x80;
const WRITE: u32 = 0x8;
const DEPTH_WRITE: u32 = 0x10;

fn said(what: &str, done: bool) {
    use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
    static SEEN: AtomicU64 = AtomicU64::new(0);
    let n = SEEN.fetch_add(1, Relaxed) + 1;
    if n <= 8 || n.is_power_of_two() {
        tracing::info!(n, done, "early fog: {what}");
    }
}

/// Ahead of [`MASK`]: the water's surface goes into the scene's depth. True if it recorded
/// anything (the list's state is ours then).
pub(crate) fn water_in(list: &HostList, held: &mut Held, find: impl FnOnce() -> Option<(Bound, Bound, [u32; 2])>) -> bool {
    if !on() || list.is_compute() || held.water.is_some() || crate::livre::fog(1) {
        return false;
    }
    let Some(pass) = pass() else { return false };
    let Some((depth, surface, size)) = find() else {
        said("no scene's depth and water's surface among what the mask reads", false);
        return false;
    };
    see_to(0, &depth);
    see_to(1, &surface);
    let Some(under) = under(size) else { return false };
    list.uses(surface.0 as crate::object::This, &surface.1, READ);
    list.uses(depth.0 as crate::object::This, &depth.1, DEPTH_WRITE);
    list.keep(&under);
    list.keep(&surface.1.texture);
    list.keep(&depth.1.texture);
    crate::query::outside(list, || {
        crate::cardzones::own(list, "early fog: water in");
        wait(list);
        table(list, pass, &[(&depth.1.texture, DXGI_FORMAT_R32_FLOAT_X8X24_TYPELESS)], Some((&under, DXGI_FORMAT_R32_FLOAT)), true);
        // SAFETY: an open list with our root signature and views set.
        unsafe {
            list.list.SetPipelineState(&pass.keep);
            list.list.Dispatch(size[0].div_ceil(8), size[1].div_ceil(8), 1);
        }
        wait(list);
        table(list, pass, &[(&surface.1.texture, DXGI_FORMAT_R32_FLOAT)], None, false);
        cover(list, pass, &depth.1, size, &pass.put);
    });
    said("the water's surface is in the depth", true);
    held.water = Some((depth, surface, under));
    true
}

/// Behind [`FAR`], or before the list goes elsewhere: the depth as it was. True as [`water_in`].
pub(crate) fn water_out(list: &HostList, held: &mut Held) -> bool {
    let Some((depth, surface, under)) = held.water.take() else { return false };
    let Some(pass) = pass() else { return false };
    // SAFETY: a live resource.
    let of = unsafe { depth.1.texture.GetDesc() };
    let readable = [crate::host::transition(&under, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE)];
    let written = [crate::host::transition(&under, D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE, D3D12_RESOURCE_STATE_UNORDERED_ACCESS)];
    crate::query::outside(list, || {
        crate::cardzones::own(list, "early fog: water out");
        wait(list);
        // SAFETY: an open list; the image is ours and in that state between the lists.
        unsafe { list.list.ResourceBarrier(&readable) };
        table(list, pass, &[(&surface.1.texture, DXGI_FORMAT_R32_FLOAT), (&under, DXGI_FORMAT_R32_FLOAT)], None, false);
        cover(list, pass, &depth.1, [of.Width as u32, of.Height], &pass.back);
        // SAFETY: as above.
        unsafe { list.list.ResourceBarrier(&written) };
    });
    true
}

/// Ahead of the first [`LIGHTS`]: the brightness behind the rays. True as [`water_in`].
pub(crate) fn brightness(list: &HostList, held: &mut Held) -> bool {
    let Some([light, through, bright]) = held.marched.take() else { return false };
    if crate::livre::fog(2) {
        return false;
    }
    let Some(pass) = pass() else { return false };
    let Some((picture, between)) = PICTURE.lock().unwrap_or_else(|e| e.into_inner()).clone() else { return false };
    // SAFETY: live resources.
    let [rays, seen, thin, lit] =
        [&bright, &picture, &through, &light].map(|t| unsafe { t.1.texture.GetDesc() });
    if (thin.Width, thin.Height) != (rays.Width, rays.Height) || (lit.Width, lit.Height) != (rays.Width, rays.Height) {
        said("the march's images are of several sizes", false);
        return false;
    }
    for (t, state) in [(&picture, READ), (&light, READ), (&through, READ), (&bright, WRITE)] {
        list.uses(t.0 as crate::object::This, &t.1, state);
        list.keep(&t.1.texture);
    }
    crate::cardzones::own(list, "early fog: brightness");
    wait(list);
    table(
        list,
        pass,
        &[(&picture.1.texture, seen.Format), (&light.1.texture, lit.Format), (&through.1.texture, thin.Format)],
        Some((&bright.1.texture, rays.Format)),
        true,
    );
    // SAFETY: an open list with our root signature and views set.
    unsafe {
        list.list.SetPipelineState(&pass.bright);
        list.list.SetComputeRoot32BitConstants(1, 2, between.as_ptr().cast(), 0);
        list.list.Dispatch((rays.Width as u32).div_ceil(8), rays.Height.div_ceil(8), 1);
    }
    wait(list);
    said("the brightness behind the rays is worked out in its place", true);
    true
}

#[cfg(test)]
mod tests {
    #[test]
    fn its_programs_compile() {
        use windows::core::s;
        for (part, entry, target) in [
            ("KEEP", s!("keep"), s!("cs_5_1")),
            ("BRIGHT", s!("behind"), s!("cs_5_1")),
            ("DRAW", s!("corner"), s!("vs_5_1")),
            ("DRAW", s!("put"), s!("ps_5_1")),
            ("DRAW", s!("back"), s!("ps_5_1")),
        ] {
            assert!(crate::host::compile(&format!("#define {part}\n{}", super::SOURCE), entry, target).is_ok());
        }
    }
}
