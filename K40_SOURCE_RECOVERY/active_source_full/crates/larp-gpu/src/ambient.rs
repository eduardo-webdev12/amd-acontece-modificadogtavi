//! A stand-in for the indirect light the title traces rays for, on a host
//! without ray tracing (the RX 580 port).
//!
//! Ported from Darner (github.com/tyr0nsur/Darner, `crates/darner-gpu/src/ambient.rs`,
//! GPL-3.0-or-later), itself from beloooo's find (commits 06031237, 4f45ab88,
//! cd9f78ce) and its contributors. Only the diffuse part is taken.
//!
//! With no ray tracing the title's rays find nothing. Its program that
//! resolves the diffuse light of its screen probes
//! (`CS_ScreenProbes_TemporalResolve_*`) then leaves the sky's light outdoors
//! and nothing indoors (walls are black where no lamp or sun reaches). Right
//! after that program the light is raised to an estimate worked out from the
//! frame and bounded by a multiple of it: the light the visible surfaces send
//! out (`CS_CacheScreenSpaceRadiance`, the frame before) averaged in 64x36
//! cells, gathered at 160x90 points as a directional value, shaded in creases
//! from the scene's depth.
//!
//! `LARP_AMBIENT`: unset or `0`/`off`: the title's own output; a number: that
//! share of the estimate (1: all of it); `constant:<level>`: a constant.
//! `LARP_AMBIENT_SHADE=<strength>,<radius in metres>` sets the creases.
//! `LARP_AMBIENT_HOLD=<share>` (0 to 0.9): how much comes from the room's
//! slow mean.
//!
//! acontese-amdlegacy (22/12/2026): what else the missing rays leave with the sky's light. The
//! reflection rays that found nothing get it from `CS_RayMiss`: shiny floors, tables and glass
//! are white indoors ("Jason's house" in pascalvodka's notes). Off unless set, only with an
//! estimate, never on water (the depth is of what lies under it):
//! - `LARP_AMBIENT_REFLECT=<times>`: held under that multiple of the light around or along the
//!   reflected direction, whichever is more; its colour kept (aura's cap, with a direction).
//! - `LARP_AMBIENT_SPECULAR=<share>[,<sky>]`: replaced by that share of the light along the
//!   reflected direction; `sky` of it stays the title's (pascalvodka). Wins over `_REFLECT`.
//! - `LARP_AMBIENT_ROOM=<times>`: only on surfaces the title marks as inside a room (bit 3 of the
//!   scene's stencil, as bymsec/victory-rx580 found): what is over that multiple of the light around
//!   becomes the room's own light at that multiple. Outdoors is left alone. Wins over the two above.
//! - `LARP_AMBIENT_RAYMISS=0`: the program left out for opaque and transparent surfaces (its
//!   indirect executions: the title makes no other).
//! - `LARP_AMBIENT_ALPHA=<times>`, `LARP_AMBIENT_AIR=<times>`: the light glass and particles take
//!   from their volume (`CS_SpatialFilterAlpha`), and what the air scatters
//!   (`CS_AccumulateLocalLightInscatteringVolume`), under that multiple of the light around.
//! - `LARP_AMBIENT_WINDOW=<m2>`: the most a cell weighs by its distance squared (aura: 100), so a
//!   sunny window does not light the whole room; changes the diffuse estimate too.
//! - `LARP_AMBIENT_LIVE=<file>`: lines `reflect=1.5`, `specular=0.4,0`, `raymiss=0`, `alpha=1`,
//!   `air=1.5`, `window=100` over the above, read again as the file changes (`crate::tune`, tests).
//!
//! From nogueiraaaabb/aura and CheatoOfficial/pascalvodka (both GPL-3.0-or-later; there from
//! Larp-Fall 3.0.0 and VIctory-Hydra).

use std::sync::{Mutex, OnceLock};

use windows::Win32::Graphics::Direct3D12::*;
use windows::core::s;

use crate::host::{HostList, host};

/// Programs of the title the stand-in follows.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Role {
    /// Resolves the diffuse light.
    Resolve,
    /// Keeps the light visible surfaces send out.
    Radiance,
    /// Gives the reflection rays that found nothing the sky's light.
    Miss,
    /// Filters the light glass and particles take from their volume.
    Alpha,
    /// Adds the lamps' light to what the air scatters.
    Air,
}

impl Role {
    /// Its place in the notes (`draw::AMBIENT_NOTES`).
    pub(crate) fn index(self) -> usize {
        match self {
            Role::Resolve => 0,
            Role::Radiance => 1,
            Role::Miss => 2,
            Role::Alpha => 3,
            Role::Air => 4,
        }
    }

    /// Whether the image it writes is a volume.
    pub(crate) fn volume(self) -> bool {
        matches!(self, Role::Alpha | Role::Air)
    }
}

/// The program's part in this, by its name in the container.
pub(crate) fn role(container: &[u8]) -> Option<Role> {
    let has = |name: &[u8]| container.windows(name.len()).any(|w| w == name);
    if has(b"CS_ScreenProbes_TemporalResolve") {
        Some(Role::Resolve)
    } else if has(b"CS_CacheScreenSpaceRadiance") {
        Some(Role::Radiance)
    } else if is_miss(container) {
        Some(Role::Miss)
    } else if has(b"CS_SpatialFilterAlpha") {
        Some(Role::Alpha)
    } else if has(b"CS_AccumulateLocalLightInscatteringVolume") {
        Some(Role::Air)
    } else {
        None
    }
}

/// `CS_RayMiss_` and the eight hex digits of a variant's hash (not `CS_RayMiss_Volumetrics`, nor
/// the screen probes' `CS_ScreenProbe_RayMiss`).
fn is_miss(container: &[u8]) -> bool {
    const NAME: &[u8] = b"CS_RayMiss_";
    container
        .windows(NAME.len() + 8)
        .any(|w| w.starts_with(NAME) && w[NAME.len()..].iter().all(u8::is_ascii_hexdigit))
}

/// Where the resolve writes the diffuse light (R9G9B9E5 as 32-bit integers)
/// and reads the scene's depth, and where the other writes the light of
/// visible surfaces: root parameter and place in its table, in dwords.
pub(crate) const LIGHT: (u8, u32) = (1, 176);
pub(crate) const DEPTH: (u8, u32) = (0, 464);
pub(crate) const RADIANCE: (u8, u32) = (1, 16);
/// Where the resolve reads the scene's stencil, on the variants [`DEPTH`] is that plane of.
pub(crate) const STENCIL: (u8, u32) = (0, 464);
/// Where the bounded programs write; the miss program's image is half the picture's size, and
/// it reads the picture's depth.
pub(crate) const MISS: (u8, u32) = (1, 104);
pub(crate) const MISS_DEPTH: (u8, u32) = (0, 1000);
pub(crate) const ALPHA: (u8, u32) = (1, 24);
pub(crate) const AIR: (u8, u32) = (1, 32);
/// The miss program's first root constant, which surfaces its rays are of: opaque, transparent,
/// then water's.
pub(crate) const MISS_LAYERS: std::ops::RangeInclusive<u32> = 0..=1;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Set {
    Off,
    Estimate(f32),
    Constant(f32),
}

fn parse(set: &str) -> Set {
    let set = set.trim();
    let number = |t: &str| t.trim().parse::<f32>().ok().filter(|v| v.is_finite() && *v > 0.0);
    match set.strip_prefix("constant:") {
        Some(level) => number(level).map_or(Set::Off, Set::Constant),
        None => number(set).map_or(Set::Off, Set::Estimate),
    }
}

fn set() -> Set {
    static SET: OnceLock<Set> = OnceLock::new();
    *SET.get_or_init(|| {
        let set = parse(&std::env::var("LARP_AMBIENT").unwrap_or_default());
        if set != Set::Off {
            tracing::info!(?set, "a stand-in for the indirect light the title traces rays for (LARP_AMBIENT)");
        }
        set
    })
}

/// Whether the stand-in runs after the title's program of `role`: set, and
/// the host has no ray tracing (the title's rays find nothing).
pub(crate) fn on(role: Role) -> bool {
    match role {
        Role::Resolve | Role::Radiance => set() != Set::Off && !crate::rt::has_inline_rt(),
        // A bound needs the estimate's light around.
        Role::Miss | Role::Alpha | Role::Air => {
            matches!(set(), Set::Estimate(_)) && !crate::rt::has_inline_rt() && {
                let b = bounds();
                match role {
                    Role::Alpha => b.alpha > 0.0,
                    Role::Air => b.air > 0.0,
                    _ => b.reflect > 0.0 || b.specular > 0.0 || b.room > 0.0,
                }
            }
        }
    }
}

/// Whether the resolve also marks what is inside a room (`LARP_AMBIENT_ROOM`).
pub(crate) fn rooms_asked() -> bool {
    on(Role::Miss) && bounds().room > 0.0
}

/// Whether the miss program is left out for opaque and transparent surfaces
/// (`LARP_AMBIENT_RAYMISS=0`): those rays keep what the screen-space passes found.
pub(crate) fn miss_left_out() -> bool {
    !bounds().raymiss && !crate::rt::has_inline_rt()
}

/// What bounds the sky's light the missing rays leave (the module's notes); 0: off.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Bounds {
    reflect: f32,
    specular: f32,
    room: f32,
    sky: f32,
    alpha: f32,
    air: f32,
    window: f32,
    raymiss: bool,
}

impl Bounds {
    const NONE: Bounds =
        Bounds { reflect: 0.0, specular: 0.0, room: 0.0, sky: 0.0, alpha: 0.0, air: 0.0, window: 0.0, raymiss: true };

    /// A setting by its name; one not understood is off, another name nothing.
    fn put(&mut self, name: &str, value: &str) {
        let number = |v: &str| v.trim().parse::<f32>().ok().filter(|v| v.is_finite() && *v > 0.0);
        let times = number(value).map_or(0.0, |v| v.clamp(0.05, 64.0));
        match name.trim() {
            "reflect" => self.reflect = times,
            "room" => self.room = times,
            "alpha" => self.alpha = times,
            "air" => self.air = times,
            "window" => self.window = number(value).map_or(0.0, |v| v.clamp(1.0, 1e6)),
            "raymiss" => self.raymiss = value.trim() != "0",
            "specular" => {
                let mut parts = value.split(',');
                self.specular = parts.next().and_then(number).map_or(0.0, |v| v.clamp(0.05, 4.0));
                self.sky = parts.next().and_then(number).map_or(0.0, |v| v.min(1.0));
            }
            _ => {}
        }
    }

    fn with(mut self, lines: &[(String, String)]) -> Bounds {
        for (name, value) in lines {
            self.put(name, value);
        }
        self
    }
}

fn asked() -> Bounds {
    static ASKED: OnceLock<Bounds> = OnceLock::new();
    *ASKED.get_or_init(|| {
        let mut b = Bounds::NONE;
        for (name, key) in [
            ("reflect", "LARP_AMBIENT_REFLECT"),
            ("specular", "LARP_AMBIENT_SPECULAR"),
            ("room", "LARP_AMBIENT_ROOM"),
            ("alpha", "LARP_AMBIENT_ALPHA"),
            ("air", "LARP_AMBIENT_AIR"),
            ("window", "LARP_AMBIENT_WINDOW"),
            ("raymiss", "LARP_AMBIENT_RAYMISS"),
        ] {
            if let Ok(value) = std::env::var(key) {
                b.put(name, &value);
            }
        }
        if b != Bounds::NONE {
            tracing::info!(?b, "stand-in for the indirect light: the missed rays' sky bounded");
        }
        b
    })
}

/// Whether a bound is or may be asked for: their passes are made.
fn bounds_asked() -> bool {
    asked() != Bounds::NONE || crate::tune::on()
}

fn bounds() -> Bounds {
    let set = asked();
    let Some((turn, lines)) = crate::tune::now() else { return set };
    static SEEN: Mutex<(u64, Bounds)> = Mutex::new((0, Bounds::NONE));
    let mut seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
    if seen.0 != turn {
        *seen = (turn, set.with(&lines));
        tracing::info!(now = ?seen.1, "stand-in for the indirect light: bounds taken from LARP_AMBIENT_LIVE");
    }
    seen.1
}

fn hold() -> f32 {
    static HOLD: OnceLock<f32> = OnceLock::new();
    *HOLD.get_or_init(|| {
        let share = std::env::var("LARP_AMBIENT_HOLD").ok().and_then(|v| v.trim().parse::<f32>().ok()).unwrap_or(0.0);
        if share.is_finite() { share.clamp(0.0, 0.9) } else { 0.0 }
    })
}

/// The least light around in estimate mode (`LARP_AMBIENT_FLOOR`, from
/// victory-rx580; default 0.15, 0: off), in the slow mean's colour.
fn floor() -> f32 {
    static FLOOR: OnceLock<f32> = OnceLock::new();
    *FLOOR.get_or_init(|| {
        let level = std::env::var("LARP_AMBIENT_FLOOR").ok().and_then(|v| v.trim().parse::<f32>().ok()).unwrap_or(0.15);
        let level = if level.is_finite() { level.clamp(0.0, 2.0) } else { 0.15 };
        tracing::info!("stand-in for the indirect light: its least light around (LARP_AMBIENT_FLOOR) {level}");
        level
    })
}

/// The most light already there that is kept, as a multiple of the
/// estimate (`LARP_AMBIENT_MOST`, default 2.2 as Larp-Fall's RDNA 1 stand-in;
/// was 4): the title's indirect light without its rays holds spikes, the
/// white specks and glowing figures, and a lower top cuts them.
fn most() -> f32 {
    static MOST: OnceLock<f32> = OnceLock::new();
    *MOST.get_or_init(|| {
        let top = std::env::var("LARP_AMBIENT_MOST").ok().and_then(|v| v.trim().parse::<f32>().ok()).unwrap_or(2.2);
        let top = if top.is_finite() { top.clamp(1.0, 16.0) } else { 2.2 };
        tracing::info!("stand-in for the indirect light: the most of the light already there kept (LARP_AMBIENT_MOST) {top}");
        top
    })
}

/// `LARP_AMBIENT_ONCE=1` (from Darner): the estimate is one bounce of the
/// title's own light, not of the stand-in's too (pale rooms overexposed).
fn once() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var("LARP_AMBIENT_ONCE").is_ok_and(|v| v.trim() == "1"))
}

/// `LARP_AMBIENT_CHROMA_SCRUB` (from Darner; on unless `0`, 2026-12-09):
/// acid-green and cyan probe garbage on thin foliage dropped, and every
/// point's colour held near the tint of the estimate around it (the red and
/// green specks on sunlit floors and glass, seen on the RX 580).
fn chroma_scrub() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("LARP_AMBIENT_CHROMA_SCRUB").map_or(true, |v| v.trim() != "0");
        tracing::info!(on, "stand-in for the indirect light: colour held near the estimate's (LARP_AMBIENT_CHROMA_SCRUB)");
        on
    })
}

/// The share of the screen's light a keep brings into the cells
/// (`LARP_AMBIENT_SMOOTH`, 0.05 to 1; default 0.25): under 1 the cells
/// follow the screen over a few keeps instead of at once.
fn smooth() -> f32 {
    static SMOOTH: OnceLock<f32> = OnceLock::new();
    *SMOOTH.get_or_init(|| {
        let share = std::env::var("LARP_AMBIENT_SMOOTH").ok().and_then(|v| v.trim().parse::<f32>().ok()).unwrap_or(0.25);
        if share.is_finite() { share.clamp(0.05, 1.0) } else { 0.25 }
    })
}

/// Strength and radius of the creases' shade.
fn shade() -> [f32; 2] {
    static SET: OnceLock<[f32; 2]> = OnceLock::new();
    *SET.get_or_init(|| {
        let mut shade = [1.0, 0.6];
        let set = std::env::var("LARP_AMBIENT_SHADE").unwrap_or_default();
        for (to, v) in shade.iter_mut().zip(set.split(',')) {
            if let Ok(v) = v.trim().parse() {
                *to = v;
            }
        }
        shade
    })
}

const SOURCE: &str = r#"
#define RS "RootConstants(num32BitConstants=16, b0), DescriptorTable(SRV(t0, flags=DESCRIPTORS_VOLATILE)), DescriptorTable(UAV(u0)), UAV(u1), UAV(u2), DescriptorTable(SRV(t1, flags=DESCRIPTORS_VOLATILE)), UAV(u3), UAV(u4)"
#define CX 64
#define CY 36
#define CELLS (CX * CY)
#define PX 160
#define PY 90
cbuffer Set : register(b0) {
    float level; float constant; float strength; float radius;
    float near; float tan_y; uint width; uint height;
    float follow; float most; float air; float once;
    uint chroma_scrub;
    float least; float ambient_floor; float window;
};
Texture2D<float> depth : register(t0);
// Cells: the light they send out (then, at CELLS, the slow mean), from
// CELLS + 1 on where they are, from SHARES on the share of the title's own
// light at each of the 25 places of a cell the keep reads (x; y: written).
#define SHARES (2 * CELLS + 1)
RWStructuredBuffer<float4> cells : register(u1);
// Three a point: red, green and blue, each a mean and a direction.
RWStructuredBuffer<float4> points : register(u2);
#define POINTS_READY (PX * PY * 3)
// From here on, one a point: x, how much of what is seen there is inside a room (`mark_rooms`).
#define ROOMS (POINTS_READY + 1)
// The points gathered ahead on the compute queue (`ahead`), as `points`, and the groups the
// gather has left to run in its own place.
RWStructuredBuffer<float4> fresh : register(u3);
RWStructuredBuffer<uint> left : register(u4);
static const float3 LUMA = float3(0.2126, 0.7152, 0.0722);
// `LARP_AMBIENT_HOLD` (#305): the slow mean's share of a point's light (0:
// the old 0.2), and the mean falls four times slower than it rises, so a lamp
// leaving the view no longer darkens the room at once.
#ifndef HOLD
#define HOLD 0.0
#endif
static const float MEAN_SHARE = HOLD > 0.0 ? HOLD : 0.2;
#ifndef SMOOTH
#define SMOOTH 1.0
#endif

// The point seen at a texel, in metres from the eye (x right, y up, z away).
float3 seen(int2 p, float2 size) {
    float d = depth.Load(int3(clamp(p, int2(0, 0), int2(size) - 1), 0));
    float z = min(near / max(d, 1e-7), 1000.0);
    float2 ndc = (float2(p) + 0.5) / size * 2.0 - 1.0;
    return float3(ndc.x * tan_y * size.x / size.y * z, -ndc.y * tan_y * z, z);
}

#ifdef KEEP
RWTexture2D<float3> radiance : register(u0);
[RootSignature(RS)]
[numthreads(8, 4, 1)]
void keep(uint3 at : SV_DispatchThreadID) {
    uint w, h;
    radiance.GetDimensions(w, h);
    float3 sum = 0;
    for (uint y = 0; y < 5; y++) for (uint x = 0; x < 5; x++) {
        uint2 p = uint2((float2(at.xy) + (float2(x, y) + 0.5) / 5.0) * float2(w, h) / float2(CX, CY));
        float3 c = max(radiance[p], 0.0);
        c = any(isnan(c)) || any(isinf(c)) ? 0.0 : c;
        // Lamps and glints count, but not for everything.
        c /= max(1.0, dot(c, LUMA) / 20.0);
        // Not the stand-in's own light, reflected (`once`).
        float4 share = cells[SHARES + (at.y * CX + at.x) * 25 + y * 5 + x];
        sum += once > 0.0 && share.y > 0.0 ? c * saturate(share.x) : c;
    }
    // Smoothed over the keeps (`LARP_AMBIENT_SMOOTH`, the share a keep
    // brings): a frame whose screen light jumps (the title's own cache
    // refreshed in turns) no longer makes the estimate blink frame by frame.
    float4 had = cells[at.y * CX + at.x];
    float3 now = sum / 25.0;
    bool fine = had.a > 0.0 && !any(isnan(had.rgb)) && !any(isinf(had.rgb));
    cells[at.y * CX + at.x] = float4(fine ? lerp(had.rgb, now, SMOOTH) : now, 1.0);
}
// acontese-amdlegacy: 256 threads sum the cells and the group adds the sums (was one
// thread reading all 2,304 one after the other).
groupshared float3 m_part[256];
[RootSignature(RS)]
[numthreads(256, 1, 1)]
void mean(uint gi : SV_GroupIndex) {
    float3 part = 0;
    for (uint j = gi; j < CELLS; j += 256) part += cells[j].rgb;
    m_part[gi] = part;
    GroupMemoryBarrierWithGroupSync();
    for (uint s = 128; s > 0; s >>= 1) {
        if (gi < s) m_part[gi] += m_part[gi + s];
        GroupMemoryBarrierWithGroupSync();
    }
    if (gi != 0) return;
    float3 sum = m_part[0];
    float4 was = cells[CELLS];
    float3 now = sum / CELLS;
    float rate = HOLD > 0.0 && dot(now, LUMA) < dot(was.rgb, LUMA) ? follow * 0.25 : follow;
    cells[CELLS] = float4(was.a > 0.0 ? lerp(was.rgb, now, rate) : now, 1.0);
}
#endif

#ifdef PLACE
[RootSignature(RS)]
[numthreads(8, 4, 1)]
void place(uint3 at : SV_DispatchThreadID) {
    float2 size = float2(width, height);
    float3 p = seen(int2((float2(at.xy) + 0.5) * size / float2(CX, CY)), size);
    cells[CELLS + 1 + at.y * CX + at.x] = float4(p, window > 0.0 ? min(p.z * p.z, window) : p.z * p.z);
}
#endif

#ifdef GATHER
// acontese-amdlegacy (Polaris): 64 points a group, the cells taken into the group's
// memory 64 at a time, so each cell is read from the card's memory once a group and not
// once a point (was 8x2 threads, a quarter of a 64-lane wave, each point reading all
// 2,304 cells twice). The sums are the same, in the same order of cells.
#define GT 64
groupshared float4 g_where[GT];
groupshared float3 g_light[GT];
[RootSignature(RS)]
[numthreads(GT, 1, 1)]
void gather(uint3 group : SV_GroupID, uint gi : SV_GroupIndex) {
    // The CPU can record a keep ahead of a gather that executes first: then nothing is
    // written (tested at the end, so that every thread reaches the group's barriers).
    bool ready = cells[CELLS].a != 0.0;
    uint index = group.x * GT + gi;
    bool real = index < PX * PY;
    uint2 at = uint2(index % PX, min(index / PX, PY - 1));
    float2 size = float2(width, height);
    float3 p = seen(int2((float2(at) + 0.5) * size / float2(PX, PY)), size);
    float r2 = 0.25 + 0.0025 * p.z * p.z;
    float whole = 0;
    float3 toward = 0, light = 0, red = 0, green = 0, blue = 0;
    for (uint base = 0; base < CELLS; base += GT) {
        g_where[gi] = cells[CELLS + 1 + base + gi];
        g_light[gi] = cells[base + gi].rgb;
        GroupMemoryBarrierWithGroupSync();
        [unroll(8)]
        for (uint k = 0; k < GT; k++) {
            float4 c = g_where[k];
            float3 L = g_light[k];
            float3 d = c.xyz - p;
            float dd = dot(d, d);
            float w = c.w / (dd + r2);
            float3 dir = d * rsqrt(dd + 0.25 * r2);
            whole += w;
            toward += w * dir;
            light += w * L;
            red += w * L.r * dir;
            green += w * L.g * dir;
            blue += w * L.b * dir;
        }
        GroupMemoryBarrierWithGroupSync();
    }
    if (!real || !ready) return;
    whole = max(whole, 1e-6);
    light /= whole;
    toward /= whole;
    uint at0 = index * 3;
    points[at0] = float4(red / whole - light.r * toward, light.r);
    points[at0 + 1] = float4(green / whole - light.g * toward, light.g);
    points[at0 + 2] = float4(blue / whole - light.b * toward, light.b);
    // The UAV barrier after this dispatch makes the points and flag visible together.
    if (at0 == 0) points[POINTS_READY] = float4(1, 0, 0, 0);
}
#endif

#ifdef TAKE
// The points gathered ahead take the place of the frame before's; if none were, all is left to
// the gather here.
[RootSignature(RS)]
[numthreads(64, 1, 1)]
void take(uint3 at : SV_DispatchThreadID) {
    bool there = fresh[POINTS_READY].x != 0.0;
    if (at.x == 0) { left[0] = there ? 0u : (PX * PY + 63) / 64; left[1] = 1u; left[2] = 1u; }
    if (!there || at.x > POINTS_READY) return;
    points[at.x] = fresh[at.x];
}
#endif

#ifdef NONE
[RootSignature(RS)]
[numthreads(1, 1, 1)]
void none() { fresh[POINTS_READY] = 0; }
#endif

#ifdef AIR
RWTexture3D<float4> scattered : register(u0);
// No more than a multiple of the light around: of the room as the last
// seconds showed it, and of the surface seen in this direction (towards a
// window the air outside may be as bright as the sky is). With AIR_ROOM
// (`DARNER_AMBIENT_AIR_ROOM=1`, [`air_room_asked`]) the near air is held to the
// lesser of the room's light and the surface's in that direction, so a room
// mean raised by a menu, a lamp or the outdoors before cannot fill a dark
// interior with a milky veil (old GitHub #1395).
[RootSignature(RS)]
[numthreads(8, 8, 2)]
void clear_air(uint3 at : SV_DispatchThreadID) {
    uint w, h, d;
    scattered.GetDimensions(w, h, d);
    if (at.x >= w || at.y >= h || at.z >= d) return;
    float4 room = cells[CELLS];
    if (room.a == 0.0) return;
    uint2 q = min(uint2((float2(at.xy) + 0.5) / float2(w, h) * float2(PX, PY)), uint2(PX - 1, PY - 1));
    uint at0 = (q.y * PX + q.x) * 3;
    float3 seen_there = room.rgb;
    if (points[POINTS_READY].x > 0.0) {
        seen_there = float3(points[at0].w, points[at0 + 1].w, points[at0 + 2].w);
    }
    float far = float(at.z) / float(d);
#ifdef AIR_ROOM
    float seen_luma = max(dot(seen_there, LUMA), 0.0);
    float room_luma = min(max(dot(room.rgb, LUMA), 0.0), seen_luma);
    float cap = air * lerp(room_luma, seen_luma, far);
#else
    float cap = air * lerp(dot(room.rgb, LUMA), dot(seen_there, LUMA), far);
#endif
    float4 c = scattered[at];
    float3 rgb = (any(isnan(c.rgb)) || any(isinf(c.rgb))) ? 0.0 : max(c.rgb, 0.0);
    float has = dot(rgb, LUMA);
    if (has > cap && has > 1e-6) rgb *= cap / has;
    scattered[at] = float4(rgb, (isnan(c.a) || isinf(c.a)) ? 1.0 : c.a);
}
#endif

#ifdef REFLECT
RWTexture2D<float3> reflected : register(u0);
// Each texel of the reflections' image (half the picture's size): the light
// the points around send along the reflected direction, as `raise` takes it
// along the normal; `level` is the share, `constant` the share of the
// title's sky kept, made no brighter than that.
[RootSignature(RS)]
[numthreads(8, 8, 1)]
void reflect_light(uint3 at : SV_DispatchThreadID) {
    uint w, h;
    reflected.GetDimensions(w, h);
    if (at.x >= w || at.y >= h) return;
    if (cells[CELLS].a == 0.0 || points[POINTS_READY].x == 0.0) return;
    float2 size = float2(width, height);
    int2 p = int2((float2(at.xy) + 0.5) * size / float2(w, h));
    float3 c = seen(p, size);
    // Nothing is reflected by the sky.
    if (c.z >= 999.0) return;
    float3 l = seen(p + int2(-1, 0), size), r = seen(p + int2(1, 0), size);
    float3 u = seen(p + int2(0, -1), size), d = seen(p + int2(0, 1), size);
    float3 dx = abs(l.z - c.z) < abs(r.z - c.z) ? c - l : r - c;
    float3 dy = abs(u.z - c.z) < abs(d.z - c.z) ? c - u : d - c;
    float3 n = normalize(cross(dy, dx) + float3(0, 0, -1e-9));
    if (dot(n, c) > 0.0) n = -n;
    float3 v = normalize(c);
    float3 ray = v - 2.0 * dot(v, n) * n;
    float2 g = (float2(p) + 0.5) / size * float2(PX, PY) - 0.5;
    int2 g0 = int2(floor(g));
    float2 f = g - float2(g0);
    float4 sr = 0, sg = 0, sb = 0;
    float sum = 0;
    for (int k = 0; k < 4; k++) {
        int2 q = clamp(g0 + int2(k & 1, k >> 1), int2(0, 0), int2(PX, PY) - 1);
        float z = seen(int2((float2(q) + 0.5) * size / float2(PX, PY)), size).z;
        float2 b = float2(k & 1 ? f.x : 1 - f.x, k >> 1 ? f.y : 1 - f.y);
        float wgt = (b.x * b.y + 1e-3) / (0.02 + abs(z - c.z) / c.z);
        uint at0 = (q.y * PX + q.x) * 3;
        sr += wgt * points[at0];
        sg += wgt * points[at0 + 1];
        sb += wgt * points[at0 + 2];
        sum += wgt;
    }
    float3 all = float3(sr.w, sg.w, sb.w) / sum;
    // Radiance from the first moments: three times the direction's share
    // for an even spread of directions, a little less for a smooth image.
    float3 found = all + 2.0 * float3(dot(sr.xyz, ray), dot(sg.xyz, ray), dot(sb.xyz, ray)) / sum;
    found = clamp(found, 0.1 * all, 3.0 * all);
    found = lerp(found, cells[CELLS].rgb, MEAN_SHARE) * level;
    found = any(isnan(found)) || any(isinf(found)) ? 0.0 : max(found, 0.0);
    float3 was = reflected[at.xy];
#ifdef CAPPED
    // acontese-amdlegacy (`LARP_AMBIENT_REFLECT`): the title's sky kept, held under `most` times
    // the light along the reflected direction or around the surface, whichever is more.
    if (any(isnan(was)) || any(isinf(was))) {
        reflected[at.xy] = found;
        return;
    }
    float3 around = lerp(all, cells[CELLS].rgb, 0.2) * level;
    around = any(isnan(around)) || any(isinf(around)) ? 0.0 : max(around, 0.0);
    float cap = max(max(dot(found, LUMA), dot(around, LUMA)) * most, 1e-6);
    float bright = dot(max(was, 0.0), LUMA);
    if (bright > cap) reflected[at.xy] = max(was, 0.0) * (cap / bright);
    return;
#endif
    was = any(isnan(was)) || any(isinf(was)) ? 0.0 : max(was, 0.0);
    float has = dot(was, LUMA);
    was *= min(1.0, dot(found, LUMA) / max(has, 1e-6));
    reflected[at.xy] = lerp(found, was, constant);
}
#endif

#ifdef BOUND
RWTexture2D<float3> reflected : register(u0);
// The same image where the scene's depth was not among the program's tables
// (no point, no normal, so no reflected direction): each texel takes the
// light the points around the surface seen there hold, whatever its
// direction, and the room's slow mean before any point was gathered.
// `level` and `constant` as above.
[RootSignature(RS)]
[numthreads(8, 8, 1)]
void bound_light(uint3 at : SV_DispatchThreadID) {
    uint w, h;
    reflected.GetDimensions(w, h);
    if (at.x >= w || at.y >= h) return;
    float4 room = cells[CELLS];
    if (room.a == 0.0) return;
    float3 found = room.rgb;
    if (points[POINTS_READY].x > 0.0) {
        uint2 q = min(uint2((float2(at.xy) + 0.5) / float2(w, h) * float2(PX, PY)), uint2(PX - 1, PY - 1));
        uint at0 = (q.y * PX + q.x) * 3;
        float3 seen_there = float3(points[at0].w, points[at0 + 1].w, points[at0 + 2].w);
        found = lerp(seen_there, found, 0.2);
    }
    found *= level;
    found = any(isnan(found)) || any(isinf(found)) ? 0.0 : max(found, 0.0);
    float3 was = reflected[at.xy];
#ifdef CAPPED
    was = any(isnan(was)) || any(isinf(was)) ? found : max(was, 0.0);
    reflected[at.xy] = was * min(1.0, max(dot(found, LUMA) * most, 1e-6) / max(dot(was, LUMA), 1e-6));
    return;
#endif
    was = any(isnan(was)) || any(isinf(was)) ? 0.0 : max(was, 0.0);
    float has = dot(was, LUMA);
    was *= min(1.0, dot(found, LUMA) / max(has, 1e-6));
    reflected[at.xy] = lerp(found, was, constant);
}
#endif

#ifdef RAISE
RWTexture2D<uint> light : register(u0);
float3 unpack(uint v) {
    return float3(v & 511, (v >> 9) & 511, (v >> 18) & 511) * exp2(float(v >> 27) - 24.0);
}
uint pack(float3 c) {
    c = clamp(c, 0.0, 65408.0);
    float top = max(c.r, max(c.g, c.b));
    int e = clamp(int(floor(log2(max(top, 1e-9)))) + 16, 0, 31);
    float scale = exp2(float(24 - e));
    if (top * scale >= 511.5) { e = min(e + 1, 31); scale = exp2(float(24 - e)); }
    uint3 m = min(uint3(c * scale + 0.5), 511u);
    return m.r | (m.g << 9) | (m.b << 18) | (uint(e) << 27);
}
// acontese-amdlegacy: the twelve places around a pixel, (cos, sin)(i * 2.399963) *
// sqrt((i + 0.5) / 12), turned by the pixel's angle: a sine and a cosine a pixel in place of
// twenty-four, the same places.
static const float2 AROUND[12] = { float2(0.204124145, 0.000000000), float2(-0.260699212, 0.238821944), float2(0.039903992, -0.454687810), float2(0.328594836, 0.428593164), float2(-0.603011493, -0.106663671), float2(0.571224618, -0.363367265), float2(-0.191062615, 0.710747314), float2(-0.364380125, -0.701589000), float2(0.790557203, 0.288708576), float2(-0.822441784, 0.339494003), float2(0.396469678, -0.847237744), float2(0.292984806, 0.934073464) };
[RootSignature(RS)]
[numthreads(8, 8, 1)]
void raise(uint3 at : SV_DispatchThreadID) {
    float2 size = float2(width, height);
#ifdef TAKEN
    // (Taken: the next frame's are to be gathered anew.)
    if (all(at.xy == 0u)) fresh[POINTS_READY] = 0;
#endif
    if (at.x >= width || at.y >= height) return;
    int2 p = int2(at.xy);
    float3 c = seen(p, size);
    float3 l = seen(p + int2(-1, 0), size), r = seen(p + int2(1, 0), size);
    float3 u = seen(p + int2(0, -1), size), d = seen(p + int2(0, 1), size);
    float3 dx = abs(l.z - c.z) < abs(r.z - c.z) ? c - l : r - c;
    float3 dy = abs(u.z - c.z) < abs(d.z - c.z) ? c - u : d - c;
    float3 n = normalize(cross(dy, dx) + float3(0, 0, -1e-9));
    if (dot(n, c) > 0.0) n = -n;
    // How open it is (as in beloooo's cd9f78ce).
    float open = 1.0;
    float px = min(radius * size.y / (2.0 * tan_y * c.z), 128.0);
    float noise = frac(52.9829189 * frac(dot(float2(p), float2(0.06711056, 0.00583715))));
    if (strength > 0.0 && px >= 1.5 && c.z < 400.0) {
        float sum = 0.0;
        const int N = 12;
        float sn, cn;
        sincos(noise * 6.2831853, sn, cn);
        sn *= px;
        cn *= px;
        [unroll]
        for (int i = 0; i < N; i++) {
            float2 o = float2(AROUND[i].x * cn - AROUND[i].y * sn, AROUND[i].y * cn + AROUND[i].x * sn);
            float3 v = seen(p + int2(round(o)), size) - c;
            float vv = dot(v, v);
            float over = dot(v, n) - 0.004 * c.z - 0.005;
            sum += max(over, 0.0) / sqrt(vv + 1e-6) * saturate(1.0 - vv / (radius * radius));
        }
        open = saturate(1.0 - strength * 2.0 * sum / N);
    }
    float3 found;
    if (constant > 0.0) {
        found = float3(1.0, 0.98, 0.94) * constant * open;
        light[p] = pack(found);
        return;
    }
    // Preserve the title's light until a keep and gather have executed.
    if (cells[CELLS].a == 0.0 || points[POINTS_READY].x == 0.0) return;
    // Between the four points around, those at its own depth first; which
    // four is dithered a little.
    float2 g = (float2(p) + 0.5) / size * float2(PX, PY) - 0.5 + (noise - 0.5) * 0.5;
    int2 g0 = int2(floor(g));
    float2 f = g - float2(g0);
    float4 sr = 0, sg = 0, sb = 0;
    float sum = 0;
    for (int k = 0; k < 4; k++) {
        int2 q = clamp(g0 + int2(k & 1, k >> 1), int2(0, 0), int2(PX, PY) - 1);
        float z = seen(int2((float2(q) + 0.5) * size / float2(PX, PY)), size).z;
        float2 b = float2(k & 1 ? f.x : 1 - f.x, k >> 1 ? f.y : 1 - f.y);
        float w = (b.x * b.y + 1e-3) / (0.02 + abs(z - c.z) / c.z);
        uint at0 = (q.y * PX + q.x) * 3;
        sr += w * points[at0];
        sg += w * points[at0 + 1];
        sb += w * points[at0 + 2];
        sum += w;
    }
    float3 all = float3(sr.w, sg.w, sb.w) / sum;
    found = all + 1.2 * float3(dot(sr.xyz, n), dot(sg.xyz, n), dot(sb.xyz, n)) / sum;
    found = clamp(found, 0.2 * all, 2.5 * all);
    found = lerp(found, cells[CELLS].rgb, MEAN_SHARE) * level * open;
    // (`LARP_AMBIENT_FLOOR`, from victory-rx580) Never under the floor, in
    // the slow mean's colour (its saturation held to a sane range): looking
    // at dark ground no longer turns the shade black.
    if (ambient_floor > 0.0) {
        float3 mean = max(cells[CELLS].rgb, 0.0);
        mean = (isnan(mean) || isinf(mean)) ? 0.0 : mean;
        float3 tint = mean / max(dot(mean, LUMA), 1e-4);
        tint = dot(mean, LUMA) > 1e-5 ? clamp(tint, 0.6, 1.6) : float3(1.0, 0.98, 0.94);
        // acontese-amdlegacy (0.5.0 selective night merge): never over half of the slow mean.
        // At night all real light sits below the fixed floor, washing out sky and streetlights.
        float low = min(ambient_floor, 0.5 * dot(mean, LUMA));
        found = max(found, tint * low * open);
    }
    found = (isnan(found) || isinf(found)) ? 0.0 : max(found, 0.0);
    float3 was = unpack(light[p]);
    was = (isnan(was) || isinf(was)) ? 0.0 : max(was, 0.0);
    // Magenta/violet garbage the probes' memory held (green far under red and
    // blue): dropped, as VIctory-Belobug-AMD does (ambient.rs, "Filter magenta
    // garbage probes"). Seen on an RTX 5080 as a purple-blue glow on a lit
    // sheet of paper in the prison cell; not an AMD-only fault.
    if (was.g < 0.68 * min(was.r, was.b) && max(was.r, was.b) > 0.004) was = 0.0;
    // And the bluer kind of it (blue over 2.5x green and over red): left as
    // a faint violet by the line above. The sky's light keeps green above
    // 0.4x blue, sunsets keep blue low, so neither is touched.
    if (was.b > 2.5 * was.g && was.b > was.r && was.b > 0.004) was = 0.0;
    if ((chroma_scrub & 1u) != 0u) {
        // Opt-in chromatic probe-garbage scrub (`DARNER_AMBIENT_CHROMA_SCRUB=1`):
        // acid-green (> 2.5x max(r, b)) and electric-cyan (r < 0.35 * min(g, b))
        // spikes left by unbuilt/stale screen probes on thin foliage edges.
        // Daylight, blue sky, coastal/deep water tones, warm sunset/lamp light,
        // and natural foliage bounce stay within these channel ratios.
        if (was.g > 2.5 * max(was.r, was.b) && was.g > 0.004) was = 0.0;
        if (was.r < 0.35 * min(was.g, was.b) && max(was.g, was.b) > 0.004) was = 0.0;
        // Each channel's share of the light held within 0.6x to 1.6x of the
        // estimate's share there: red, green and pink specks lose their
        // colour (and so most of their light), true tints stay.
        float wl = dot(was, LUMA);
        float fl = dot(found, LUMA);
        if (wl > 1e-5 && fl > 1e-5) {
            float3 ft = max(found, 0.0) / fl;
            float3 wt = clamp(was / wl, 0.80 * ft, 1.25 * ft);
            was = wt * (wl / max(dot(wt, LUMA), 1e-5)) * min(1.0, dot(wt, LUMA));
        }
    }
    // What the program left counts as far as it can be true: the sky's light
    // outdoors, not the blocks of other memory.
    float top = max(dot(found, LUMA) * most, 1e-6);
    float has = dot(was, LUMA);
    was *= min(1.0, top / max(has, 1e-6));
    // Never under `least` times the estimate (1 without rays; the band's with them).
    float3 now = max(was, found * least);
    light[p] = pack(now);
    if (once > 0.0) {
        // At the places the next keep reads, the share of the light that is
        // the title's own.
        float2 gc = (float2(p) + 0.5) / size * float2(CX, CY);
        uint2 cell = min(uint2(gc), uint2(CX - 1, CY - 1));
        uint2 k = min(uint2((gc - float2(cell)) * 5.0), uint2(4, 4));
        uint2 q = uint2((float2(cell) + (float2(k) + 0.5) / 5.0) * size / float2(CX, CY));
        if (q.x == uint(p.x) && q.y == uint(p.y)) {
            float share = dot(was, LUMA) / max(dot(now, LUMA), 1e-6);
            cells[SHARES + (cell.y * CX + cell.x) * 25 + k.y * 5 + k.x] = float4(share, 1.0, 0.0, 0.0);
        }
    }
}
#endif

#ifdef MARK
// The scene's stencil, as the title's view gives it.
Texture2D<uint2> stencil : register(t1);
#define INSIDE 8u
// Which points are of surfaces inside a room, for the next frame's reflections (their miss
// program runs before the scene's stencil is among a program's tables).
[RootSignature(RS)]
[numthreads(8, 8, 1)]
void mark_rooms(uint3 at : SV_DispatchThreadID) {
    if (at.x >= PX || at.y >= PY) return;
    float2 size = float2(width, height);
    float inside = 0.0;
    for (int k = 0; k < 4; k++) {
        float2 o = float2(k & 1 ? 0.75 : 0.25, k >> 1 ? 0.75 : 0.25);
        int2 p = int2((float2(at.xy) + o) * size / float2(PX, PY));
        uint2 s = stencil.Load(int3(p, 0));
        if (((s.x | s.y) & INSIDE) != 0u && depth.Load(int3(p, 0)) > 0.0) inside += 0.25;
    }
    points[ROOMS + at.y * PX + at.x] = float4(inside, 0.0, 0.0, 0.0);
}
#endif

#ifdef ROOM
RWTexture2D<float3> reflected : register(u0);
// The reflections' image after the miss program (`LARP_AMBIENT_ROOM`): inside a room, no sky.
[RootSignature(RS)]
[numthreads(8, 8, 1)]
void room_light(uint3 at : SV_DispatchThreadID) {
    uint w, h;
    reflected.GetDimensions(w, h);
    if (at.x >= w || at.y >= h) return;
    if (cells[CELLS].a == 0.0 || points[POINTS_READY].x == 0.0) return;
    uint2 q = min(uint2((float2(at.xy) + 0.5) / float2(w, h) * float2(PX, PY)), uint2(PX - 1, PY - 1));
    uint i = q.y * PX + q.x;
    bool indoor = points[ROOMS + i].x >= 0.5;
    float3 found = lerp(float3(points[i * 3].w, points[i * 3 + 1].w, points[i * 3 + 2].w), cells[CELLS].rgb, 0.2) * level;
    found = any(isnan(found)) || any(isinf(found)) ? 0.0 : max(found, 0.0);
    float3 was = reflected[at.xy];
    if ((chroma_scrub & 2u) != 0u) {
        reflected[at.xy] = found;
        return;
    }
    if (any(isnan(was)) || any(isinf(was))) {
        reflected[at.xy] = found * (indoor ? most : 1.0);
        return;
    }
    bool neg = any(was < 0.0);
    was = max(was, 0.0);
    float found_luma = dot(found, LUMA);
    float was_luma = dot(was, LUMA);
    bool violet = (was.g < 0.68 * min(was.r, was.b) && max(was.r, was.b) > 0.004)
        || (was.b > 2.5 * was.g && was.b > was.r && was.b > 0.004);
    bool bad_chroma = (chroma_scrub & 1u) != 0u && (
        (was.g > 2.5 * max(was.r, was.b) && was.g > 0.004)
        || (was.r < 0.35 * min(was.g, was.b) && max(was.g, was.b) > 0.004)
        || (was.r > 3.5 * max(was.g, was.b) && was.r > 0.004)
        || (was.r > 2.5 * max(was.g, was.b) && was.r > 0.004 && was_luma > max(found_luma * 3.0, 0.02))
    );
    // Outdoors, require the pixel to actually spike above the surrounding
    // estimate so normal daytime turquoise/blue/cyan water reflections never
    // flip against the coarse 160x90 cell grid and flicker into blocky patches.
    bool is_spike = was_luma > max(found_luma * 3.0, 0.02);
    if ((indoor || is_spike) && (violet || bad_chroma)) {
        reflected[at.xy] = found;
        return;
    }
    // Outdoors: leave valid lighting and water reflections untouched.
    if (!indoor) {
        if (neg) reflected[at.xy] = was;
        return;
    }
    if (was_luma > found_luma * most) reflected[at.xy] = found * most;
}
#endif

#ifdef CLEAR
[RootSignature(RS)]
[numthreads(64, 1, 1)]
void clear(uint3 at : SV_DispatchThreadID) {
    uint n, s;
    cells.GetDimensions(n, s);
    if (at.x < n) cells[at.x] = 0;
    points.GetDimensions(n, s);
    if (at.x < n) points[at.x] = 0;
}
#endif
"#;

/// The passes' root constants (the `Set` cbuffer of [`SOURCE`]), and the
/// places in them of the band's top and floor (`most`, `least`).
const WORDS: usize = 16;
const WINDOW: usize = 15;
const FLOOR: usize = 14;
const MOST: usize = 9;
const LEAST: usize = 13;

/// Bytes of the cells' buffer and of the points'.
const CELLS: u64 = 64 * 36;
const CELL_BYTES: u64 = (2 * CELLS + 1 + 25 * CELLS) * 16;
const POINT_BYTES: u64 = (160 * 90 * 4 + 1) * 16;

struct Pass {
    root: ID3D12RootSignature,
    clear: ID3D12PipelineState,
    keep: ID3D12PipelineState,
    mean: ID3D12PipelineState,
    place: ID3D12PipelineState,
    gather: ID3D12PipelineState,
    raise: ID3D12PipelineState,
    /// [`ahead`]'s: the points taken, `raise` behind them, none taken; and the gather's groups.
    early: Option<Early>,
    /// The bounds' passes ([`EXTRA`]'s order), made only when one is or may be asked for.
    extra: Vec<ID3D12PipelineState>,
    cells: ID3D12Resource,
    points: ID3D12Resource,
}
// SAFETY: D3D12 objects are free-threaded.
unsafe impl Send for Pass {}
// SAFETY: as above.
unsafe impl Sync for Pass {}

struct Early {
    take: ID3D12PipelineState,
    raise: ID3D12PipelineState,
    none: ID3D12PipelineState,
    fresh: ID3D12Resource,
    left: ID3D12Resource,
    signature: ID3D12CommandSignature,
}

/// The bounds' passes: the reflections' (replaced, capped; then the same without the picture's
/// depth), the volumes', and the rooms' (where they are; no sky in them).
const EXTRA: [(&str, windows::core::PCSTR); 7] = [
    ("REFLECT", s!("reflect_light")),
    ("REFLECT\n#define CAPPED", s!("reflect_light")),
    ("BOUND", s!("bound_light")),
    ("BOUND\n#define CAPPED", s!("bound_light")),
    ("AIR\n#define AIR_ROOM", s!("clear_air")),
    ("MARK", s!("mark_rooms")),
    ("ROOM", s!("room_light")),
];
const MARK: usize = 5;
const ROOM: usize = 6;

fn make(device: &ID3D12Device, buffer: impl Fn(u64) -> Option<ID3D12Resource>) -> windows::core::Result<Pass> {
    let mut root: Option<ID3D12RootSignature> = None;
    let mut pipeline = |part: &str, entry| -> windows::core::Result<ID3D12PipelineState> {
        let code = crate::host::compile(
            &format!("#define {part}\n#define HOLD {:?}\n#define SMOOTH {:?}\n{SOURCE}", hold(), smooth()),
            entry,
            s!("cs_5_1"),
        )?;
        // SAFETY: the root signature is inside the shader; plain creations.
        unsafe {
            if root.is_none() {
                root = Some(device.CreateRootSignature(0, &code)?);
            }
            let desc = D3D12_COMPUTE_PIPELINE_STATE_DESC {
                pRootSignature: std::mem::transmute_copy(&root),
                CS: D3D12_SHADER_BYTECODE { pShaderBytecode: code.as_ptr().cast(), BytecodeLength: code.len() },
                ..Default::default()
            };
            device.CreateComputePipelineState(&desc)
        }
    };
    let clear = pipeline("CLEAR", s!("clear"))?;
    let keep = pipeline("KEEP", s!("keep"))?;
    let mean = pipeline("KEEP", s!("mean"))?;
    let place = pipeline("PLACE", s!("place"))?;
    let gather = pipeline("GATHER", s!("gather"))?;
    let raise = pipeline("RAISE", s!("raise"))?;
    let early = if ahead_asked() {
        let argument =
            [D3D12_INDIRECT_ARGUMENT_DESC { Type: D3D12_INDIRECT_ARGUMENT_TYPE_DISPATCH, ..Default::default() }];
        let desc = D3D12_COMMAND_SIGNATURE_DESC {
            ByteStride: 12,
            NumArgumentDescs: 1,
            pArgumentDescs: argument.as_ptr(),
            NodeMask: 0,
        };
        let mut signature: Option<ID3D12CommandSignature> = None;
        // SAFETY: a plain creation.
        unsafe { device.CreateCommandSignature(&desc, None, &mut signature)? };
        let made = |bytes| buffer(bytes).ok_or_else(windows::core::Error::empty);
        Some(Early {
            take: pipeline("TAKE", s!("take"))?,
            raise: pipeline("RAISE\n#define TAKEN", s!("raise"))?,
            none: pipeline("NONE", s!("none"))?,
            fresh: made(POINT_BYTES)?,
            left: made(256)?,
            signature: signature.ok_or_else(windows::core::Error::empty)?,
        })
    } else {
        None
    };
    let extra = if bounds_asked() {
        EXTRA.into_iter().map(|(part, entry)| pipeline(part, entry)).collect::<windows::core::Result<_>>()?
    } else {
        Vec::new()
    };
    let made = |bytes| buffer(bytes).ok_or_else(windows::core::Error::empty);
    Ok(Pass {
        root: root.ok_or_else(windows::core::Error::empty)?,
        clear,
        keep,
        mean,
        place,
        gather,
        raise,
        early,
        extra,
        cells: made(CELL_BYTES)?,
        points: made(POINT_BYTES)?,
    })
}

/// The passes, made by a thread of ours and left out until they are: made
/// on a list thread they would hold it (the driver takes long on this card).
fn pass() -> Option<&'static Pass> {
    static PASS: OnceLock<Option<Pass>> = OnceLock::new();
    static ASKED: std::sync::Once = std::sync::Once::new();
    ASKED.call_once(|| {
        let made = std::thread::Builder::new().name("larp-ambient".into()).spawn(|| {
            let began = std::time::Instant::now();
            PASS.get_or_init(|| {
                let host = host()?;
                make(&host.device, |bytes| host.uav_buffer(crate::hostmem::Pool::Bind, bytes))
                    .inspect_err(|e| tracing::warn!(error = %e, "no stand-in for the indirect light"))
                    .ok()
            });
            tracing::info!(ms = began.elapsed().as_millis() as u64, "the passes of the stand-in for the indirect light are made");
        });
        if let Err(e) = made {
            tracing::warn!(error = %e, "no thread to make the stand-in for the indirect light");
            let _ = PASS.set(None);
        }
    });
    PASS.get()?.as_ref()
}

fn uav_barrier(list: &ID3D12GraphicsCommandList) {
    let barrier = D3D12_RESOURCE_BARRIER { Type: D3D12_RESOURCE_BARRIER_TYPE_UAV, ..Default::default() };
    // SAFETY: an open list; the barrier names no resource.
    unsafe { list.ResourceBarrier(&[barrier]) };
}

/// What the passes read and write, as views in the heap the list has set.
pub(crate) struct Views {
    /// The image the title's program just wrote.
    pub(crate) image: D3D12_GPU_DESCRIPTOR_HANDLE,
    /// The scene's depth, for [`Role::Resolve`].
    pub(crate) depth: D3D12_GPU_DESCRIPTOR_HANDLE,
    /// The scene's stencil, for [`Role::Resolve`] with [`rooms_asked`].
    pub(crate) stencil: Option<D3D12_GPU_DESCRIPTOR_HANDLE>,
    /// The size of the image.
    pub(crate) size: [u32; 2],
    /// Its slices (1 unless [`Role::volume`]).
    pub(crate) slices: u32,
    /// Whether `depth` is one ([`Role::Miss`] may have none: then the image's view again).
    pub(crate) has_depth: bool,
    /// The size of the depth.
    pub(crate) depth_size: [u32; 2],
    /// The `CS_RayMiss` layer (0 opaque, 1 transparent, 2 water; ignored for other roles).
    pub(crate) miss_layer: u32,
}

/// `LARP_AMBIENT_AHEAD=1` (acontese-amdlegacy): the light around the 160x90 points is gathered on
/// the compute queue beside the shadows of the tiles, which run once the scene's depth is done,
/// in place of right after the program it raises. It reads that depth and what the frame before
/// kept, so the points are the same; those in use (the reflections of the frame read the frame
/// before's) are replaced where they were before, behind that program.
fn ahead_asked() -> bool {
    static ASKED: OnceLock<bool> = OnceLock::new();
    *ASKED.get_or_init(|| std::env::var("LARP_AMBIENT_AHEAD").is_ok_and(|v| v.trim() == "1"))
}

/// The stretch of the shadows' programs, and the bit of `LARP_ASYNC_PASS` plus one that turns
/// this off and on.
const SHADOWS: u8 = 2;
const AHEAD: u8 = 10;

pub(crate) fn ahead_now(stretch: u8) -> bool {
    stretch == SHADOWS && ahead_asked() && crate::beside::asked(AHEAD) && on(Role::Resolve)
}

/// What the lists that take the points share with those that gather them, for the order between
/// the queues: an image the shadows' programs write.
static BESIDE: Mutex<Option<crate::earlyfix::Bound>> = Mutex::new(None);
static CLEARED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Queues a zero-allocation, in-place clear of the ambient history buffers
/// (`cells` and `points`) on the next [`Role::Radiance`] dispatch, right before
/// `keep` and `mean` repopulate them in the same command list.
static RESET_HISTORY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub(crate) fn request_history_clear() {
    RESET_HISTORY.store(true, std::sync::atomic::Ordering::Release);
}

/// Per-layer one-shot clear bitmask for `Role::Miss` (`reflected` layers 0, 1, 2).
/// Triggered by F10 "Reconstruir recursos da agua" without rebuilding pools or stalling.
static WATER_CLEAR_LAYERS: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

/// Queues a selective, non-destructive reset of the water/reflection history
/// buffers (`reflected` on layers 0..=2 and ambient `cells`/`points` on `Radiance`).
/// Returns `true` if `room_light` is active and will execute the clear on the next frame.
pub fn request_water_rebuild() -> bool {
    let active = on(Role::Miss) && bounds().room > 0.0;
    if active {
        WATER_CLEAR_LAYERS.store(0b111, std::sync::atomic::Ordering::Release);
        request_history_clear();
        tracing::info!("water rebuild: one-shot clear queued for reflected layers 0..=2 and ambient buffers");
    } else {
        request_history_clear();
        tracing::warn!("water rebuild: room_light inactive; queued ambient history clear only");
    }
    active
}

fn take_water_clear_for(role: Role, layer: u32) -> bool {
    if role != Role::Miss || layer > 2 {
        return false;
    }
    let bit = 1u8 << (layer as u8);
    let prev = WATER_CLEAR_LAYERS.fetch_and(!bit, std::sync::atomic::Ordering::AcqRel);
    let hit = (prev & bit) != 0;
    if hit {
        tracing::info!(layer, "water rebuild: clearing reflected buffer in place to estimate");
    }
    hit
}

fn take_history_clear_for(role: Role) -> bool {
    let hit = role == Role::Radiance && RESET_HISTORY.swap(false, std::sync::atomic::Ordering::AcqRel);
    if hit {
        tracing::info!("ambient: in-place history buffer clear applied on Role::Radiance");
    }
    hit
}

/// In a compute list of ours ahead of the first shadows of the tiles: gathers the points. True if
/// it recorded anything (heap, root signature and pipeline are ours then).
pub(crate) fn ahead(list: &HostList, depth: &crate::earlyfix::Bound, size: [u32; 2], written: crate::earlyfix::Bound) -> bool {
    if !CLEARED.load(std::sync::atomic::Ordering::Relaxed) || !matches!(set(), Set::Estimate(_)) {
        return false;
    }
    let Some((pass, early)) = pass().and_then(|p| Some((p, p.early.as_ref()?))) else { return false };
    let Some(view) = crate::earlyfix::depth_view(list, &depth.1.texture) else { return false };
    *BESIDE.lock().unwrap_or_else(|e| e.into_inner()) = Some(written);
    list.uses(depth.0 as crate::object::This, &depth.1, 0x40 | 0x80);
    list.keep(&pass.cells);
    list.keep(&early.fresh);
    let mut words = [0u32; WORDS];
    words[4] = 0.1f32.to_bits();
    words[5] = 0.45f32.to_bits();
    words[6] = size[0];
    words[7] = size[1];
    words[WINDOW] = bounds().window.to_bits();
    let l = &list.list;
    // SAFETY: an open compute list with our heap set; buffers the list keeps.
    unsafe {
        uav_barrier(l);
        l.SetComputeRootSignature(&pass.root);
        l.SetComputeRoot32BitConstants(0, WORDS as u32, words.as_ptr().cast(), 0);
        l.SetComputeRootDescriptorTable(1, view);
        l.SetComputeRootUnorderedAccessView(3, pass.cells.GetGPUVirtualAddress());
        l.SetComputeRootUnorderedAccessView(4, early.fresh.GetGPUVirtualAddress());
        crate::cardzones::own(list, "ambient: place ahead");
        l.SetPipelineState(&pass.place);
        l.Dispatch(8, 9, 1);
        uav_barrier(l);
        crate::cardzones::own(list, "ambient: gather ahead");
        l.SetPipelineState(&pass.gather);
        l.Dispatch((160u32 * 90).div_ceil(64), 1, 1);
    }
    static SAID: std::sync::Once = std::sync::Once::new();
    SAID.call_once(|| tracing::info!(?size, "ambient: the points are gathered ahead, beside the shadows"));
    true
}

/// After the title's program of that role, in `list` with the program's view
/// heap set. Replaces the list's compute root signature and pipeline; false
/// if it recorded nothing.
pub(crate) fn after(list: &HostList, role: Role, views: &Views) -> bool {
    let Some(pass) = pass() else {
        return false;
    };
    let (level, constant) = match set() {
        Set::Off => return false,
        Set::Estimate(level) => (level, 0.0f32),
        Set::Constant(level) => (0.0, level),
    };
    let b = bounds();
    // (Turned off since `on` was asked, `LARP_AMBIENT_LIVE`: a top of 0 would be black.)
    if match role {
        Role::Resolve | Role::Radiance => false,
        Role::Miss => b.reflect <= 0.0 && b.specular <= 0.0 && b.room <= 0.0,
        Role::Alpha => b.alpha <= 0.0,
        Role::Air => b.air <= 0.0,
    } {
        return false;
    }
    // Which of the bounds' passes, and its share, sky and top.
    let room = role == Role::Miss && b.room > 0.0;
    let replaced = role == Role::Miss && b.specular > 0.0 && !room;
    let extra = match role {
        Role::Resolve | Role::Radiance => None,
        Role::Miss if room => Some(ROOM),
        Role::Miss => Some(usize::from(!replaced) + if views.has_depth { 0 } else { 2 }),
        Role::Alpha | Role::Air => Some(4),
    };
    let extra = match extra.map(|k| pass.extra.get(k)) {
        Some(None) => return false,
        Some(Some(pso)) => Some(pso),
        None => None,
    };
    let (level, constant) = if replaced { (b.specular, b.sky) } else { (level, constant) };
    static SAID: Mutex<[u32; 5]> = Mutex::new([0; 5]);
    {
        let mut said = SAID.lock().unwrap_or_else(|e| e.into_inner());
        let said = &mut said[role.index()];
        if *said < 3 {
            *said += 1;
            tracing::info!(?role, size = ?views.size, level, constant, "a stand-in for the indirect light");
        }
    }
    list.keep(&pass.cells);
    list.keep(&pass.points);
    let [strength, radius] = shade();
    let floats = [level, constant, strength, radius, 0.1, 0.45];
    let mut words = [0u32; WORDS];
    for (to, v) in words.iter_mut().zip(floats) {
        *to = v.to_bits();
    }
    // Without rays: at least the estimate, at most `most()` times it.
    let (least, most) = (1.0f32, if room { b.room } else if role == Role::Miss { b.reflect } else { most() });
    words[6] = views.depth_size[0];
    words[7] = views.depth_size[1];
    words[8] = 0.04f32.to_bits();
    words[MOST] = most.to_bits();
    words[10] = match role {
        Role::Alpha => b.alpha,
        Role::Air => b.air,
        _ => 0.0,
    }
    .to_bits();
    words[WINDOW] = b.window.to_bits();
    words[11] = if once() { 1.0f32 } else { 0.0 }.to_bits();
    let force_clear_water = take_water_clear_for(role, views.miss_layer);
    words[12] = u32::from(chroma_scrub()) | (u32::from(force_clear_water) << 1);
    words[LEAST] = least.to_bits();
    words[FLOOR] = if constant == 0.0 { floor() } else { 0.0 }.to_bits();
    let l = &list.list;
    let early = pass.early.as_ref().filter(|_| role == Role::Resolve && constant == 0.0);
    if let Some(early) = early {
        list.keep(&early.fresh);
        list.keep(&early.left);
        if let Some(b) = BESIDE.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
            list.uses(b.0 as crate::object::This, &b.1, 0x40 | 0x80);
        }
    }
    let clear = !CLEARED.swap(true, std::sync::atomic::Ordering::Relaxed) || take_history_clear_for(role);
    // SAFETY: an open list with the heap of the views set; the title's
    // program has just used both views, so their textures are in the states
    // these views need; buffers the list keeps.
    unsafe {
        uav_barrier(l);
        l.SetComputeRootSignature(&pass.root);
        l.SetComputeRoot32BitConstants(0, WORDS as u32, words.as_ptr().cast(), 0);
        l.SetComputeRootDescriptorTable(1, views.depth);
        l.SetComputeRootDescriptorTable(2, views.image);
        l.SetComputeRootUnorderedAccessView(3, pass.cells.GetGPUVirtualAddress());
        l.SetComputeRootUnorderedAccessView(4, pass.points.GetGPUVirtualAddress());
        if let Some(early) = pass.early.as_ref() {
            l.SetComputeRootUnorderedAccessView(6, early.fresh.GetGPUVirtualAddress());
            l.SetComputeRootUnorderedAccessView(7, early.left.GetGPUVirtualAddress());
        }
        let run = |pso: &ID3D12PipelineState, x, y, z| {
            l.SetPipelineState(pso);
            l.Dispatch(x, y, z);
            uav_barrier(l);
        };
        if clear {
            // The buffers come from a pool: their first contents are not zero.
            run(&pass.clear, (POINT_BYTES / 16).max(CELL_BYTES / 16).div_ceil(64) as u32, 1, 1);
            if let Some(early) = pass.early.as_ref() {
                run(&early.none, 1, 1, 1);
            }
        }
        match role {
            Role::Radiance => {
                crate::cardzones::own(list, "ambient: keep"); run(&pass.keep, 8, 9, 1);
                crate::cardzones::own(list, "ambient: mean"); run(&pass.mean, 1, 1, 1);
            }
            Role::Resolve => {
                if let Some(early) = early {
                    use crate::host::transition;
                    let (write, read) = (D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_INDIRECT_ARGUMENT);
                    crate::cardzones::own(list, "ambient: take");
                    l.SetPipelineState(&pass.place);
                    l.Dispatch(8, 9, 1);
                    run(&early.take, (160u32 * 90 * 3 + 1).div_ceil(64), 1, 1);
                    l.ResourceBarrier(&[transition(&early.left, write, read)]);
                    crate::cardzones::own(list, "ambient: gather");
                    l.SetPipelineState(&pass.gather);
                    l.ExecuteIndirect(&early.signature, 1, &early.left, 0, None, 0);
                    l.ResourceBarrier(&[transition(&early.left, read, write)]);
                    uav_barrier(l);
                } else if constant == 0.0 {
                    crate::cardzones::own(list, "ambient: place"); run(&pass.place, 8, 9, 1);
                    crate::cardzones::own(list, "ambient: gather"); run(&pass.gather, (160u32 * 90).div_ceil(64), 1, 1);
                }
                let raise = early.map_or(&pass.raise, |e| &e.raise);
                crate::cardzones::own(list, "ambient: raise"); run(raise, views.size[0].div_ceil(8), views.size[1].div_ceil(8), 1);
                if let (Some(stencil), Some(pso)) = (views.stencil, pass.extra.get(MARK)) {
                    crate::cardzones::own(list, "ambient: rooms");
                    l.SetComputeRootDescriptorTable(5, stencil);
                    run(pso, 160u32.div_ceil(8), 90u32.div_ceil(8), 1);
                }
            }
            Role::Miss | Role::Alpha | Role::Air => {
                if let Some(pso) = extra {
                    crate::cardzones::own(list, if role == Role::Miss { "ambient: missed" } else { "ambient: air" });
                    // (the volumes' pass has two slices a group)
                    let slices = if role.volume() { views.slices.div_ceil(2) } else { 1 };
                    run(pso, views.size[0].div_ceil(8), views.size[1].div_ceil(8), slices);
                }
            }
        }
    }
    true
}

#[cfg(test)]
mod tests {
    #[test]
    fn passes_compile() {
        for (part, entry) in [
            ("CLEAR", windows::core::s!("clear")),
            ("KEEP", windows::core::s!("keep")),
            ("KEEP", windows::core::s!("mean")),
            ("PLACE", windows::core::s!("place")),
            ("GATHER", windows::core::s!("gather")),
            ("RAISE", windows::core::s!("raise")),
            ("RAISE\n#define TAKEN", windows::core::s!("raise")),
            ("TAKE", windows::core::s!("take")),
            ("NONE", windows::core::s!("none")),
        ]
        .into_iter()
        .chain(super::EXTRA)
        {
            let source = format!("#define {part}\n#define HOLD 0.0\n#define SMOOTH 0.25\n{}", super::SOURCE);
            let made = crate::host::compile(&source, entry, windows::core::s!("cs_5_1"));
            assert!(made.is_ok(), "{part}: {made:?}");
        }
    }

    #[test]
    fn names_the_bounded_programs() {
        use super::Role;
        assert_eq!(super::role(b"x:CS_RayMiss_de6b91a6_Wrapped"), Some(Role::Miss));
        assert_eq!(super::role(b"x:CS_RayMiss_Volumetrics_3c5d8c00_Wrapped"), None);
        assert_eq!(super::role(b"x:CS_ScreenProbe_RayMiss_80a88544_Wrapped"), None);
        assert_eq!(super::role(b"x:CS_SpatialFilterAlpha_1"), Some(Role::Alpha));
        assert_eq!(super::role(b"x:CS_AccumulateLocalLightInscatteringVolume_1"), Some(Role::Air));
        assert_eq!(super::role(b"x:CS_CacheScreenSpaceRadiance_1"), Some(Role::Radiance));
    }

    #[test]
    fn bounds_unset_or_wrong_are_off() {
        use super::Bounds;
        for off in ["", "0", "off", "-1", "nan", "inf"] {
            let b = Bounds::NONE.with(&crate::tune::lines(&format!("reflect={off}\nspecular={off}\nalpha={off}\nair={off}\nwindow={off}\nroom={off}")));
            assert_eq!(b, Bounds::NONE, "{off}");
        }
        let b = Bounds::NONE.with(&crate::tune::lines("# x\r\nreflect = 1.5\r\nspecular=0.4,0.2\nraymiss=0\nwindow=100\nroom=1.2\nother=3"));
        assert_eq!(b, Bounds { reflect: 1.5, specular: 0.4, room: 1.2, sky: 0.2, window: 100.0, raymiss: false, ..Bounds::NONE });
    }

    #[test]
    fn parses_the_setting() {
        assert_eq!(super::parse("0.8"), super::Set::Estimate(0.8));
        assert_eq!(super::parse("off"), super::Set::Off);
        assert_eq!(super::parse("constant:0.3"), super::Set::Constant(0.3));
    }

    #[test]
    fn history_clear_consumes_only_on_radiance() {
        use super::{Role, request_history_clear, take_history_clear_for};
        let _ = take_history_clear_for(Role::Radiance);
        assert!(!take_history_clear_for(Role::Radiance));
        request_history_clear();
        assert!(!take_history_clear_for(Role::Miss));
        assert!(!take_history_clear_for(Role::Air));
        assert!(!take_history_clear_for(Role::Resolve));
        assert!(take_history_clear_for(Role::Radiance));
        assert!(!take_history_clear_for(Role::Radiance));
    }

    #[test]
    fn water_clear_consumes_each_miss_layer_once() {
        use super::{Role, WATER_CLEAR_LAYERS, take_water_clear_for};
        WATER_CLEAR_LAYERS.store(0b111, std::sync::atomic::Ordering::Release);
        assert!(!take_water_clear_for(Role::Resolve, 0));
        assert!(!take_water_clear_for(Role::Radiance, 2));
        assert!(!take_water_clear_for(Role::Miss, 3));
        assert!(take_water_clear_for(Role::Miss, 0));
        assert!(!take_water_clear_for(Role::Miss, 0));
        assert!(take_water_clear_for(Role::Miss, 1));
        assert!(!take_water_clear_for(Role::Miss, 1));
        assert!(take_water_clear_for(Role::Miss, 2));
        assert!(!take_water_clear_for(Role::Miss, 2));
        assert_eq!(WATER_CLEAR_LAYERS.load(std::sync::atomic::Ordering::Relaxed), 0);
    }
}
