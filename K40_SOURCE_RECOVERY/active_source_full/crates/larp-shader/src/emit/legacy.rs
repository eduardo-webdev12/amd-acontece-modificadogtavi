// acontese-legacy-form:begin
//! acontese-amdlegacy: which legacy products (`0 x anything = 0`) need their guard.
//!
//! `v_mul_legacy_f32` and its accumulating forms differ from the plain product only where
//! one factor is zero and the other is an infinity or NaN. `LARP_LEGACY_FORM=4` leaves the
//! guard out where that pair cannot meet, and tests one factor only where the other cannot be
//! the zero of such a pair. For every register dword this keeps the set of
//! float classes it may hold (NaN, the infinities, zero, and by sign: under 1, 1, over 1),
//! grown over the whole program, joins and loops included, until nothing changes.
//!
//! Whatever the analysis does not know (an opcode, a bit operation, a 16-bit half, an SDWA
//! selection) may be anything, so its products keep the guard. What is taken on trust:
//!
//! - arithmetic on finite values neither overflows to an infinity nor, in a square under a
//!   reciprocal square root, underflows to zero (`v_exp_f32` is not trusted so);
//! - what [`Loads`] says of values read from outside the program.
//!
//! The marks around this file and its uses keep it out of the sources the translation cache
//! keys on, so that what form 2 made before stays valid: nothing between them may change what
//! form 2 makes. The key of every other form takes all of it (`larp-gpu` `shader_cache`).
//!
//! The water's programs keep the whole guard in forms 4 and 5 ([`is_water`]): the simulation
//! reads back what it wrote the frame before, so one infinity taken on trust would stay.
//!
//! The sign of a zero result is not kept: the legacy product gives +0, the plain one may
//! give -0.

use std::cell::Cell;
use std::collections::HashMap;

use crate::dxbc::Container;
use crate::gfx10::{Fields, Operand, Valu};
use crate::ir::{Inst, Program, Reg, Value};
use crate::structure::{Bool, Structured};

/// `LARP_LEGACY_FORM`: how a legacy product is guarded. 0 two compares with zero, 1 the same
/// the other way round, 2 one compare of the smaller magnitude (the default: what every
/// reference run uses), 3 no guard at all (a diagnostic, not what the console does), 4 the
/// guard of 2 only where [`guards`] cannot rule the bad pair out, 5 as 4 but with nothing
/// taken on trust of what vector loads read (scalar loads and attributes are, in both).
pub fn form() -> u8 {
    static FORM: std::sync::OnceLock<u8> = std::sync::OnceLock::new();
    *FORM.get_or_init(|| parse(std::env::var("LARP_LEGACY_FORM").ok().as_deref()))
}

fn parse(value: Option<&str>) -> u8 {
    value.and_then(|v| v.trim().parse().ok()).filter(|f| *f <= 5).unwrap_or(2)
}

/// What the translation cache's key takes of [`form`]: nothing for 2, so translations kept
/// before the form was part of the key (all made with 2) stay valid.
pub fn key() -> Option<u8> {
    Some(form()).filter(|f| *f != 2)
}

/// Parts of the names only the water's programs have. Case matters: `Underwater` and
/// `UNDERWATER` name what is seen through water (materials, lights, the mask), which is not here.
const WATER_WORDS: &[&str] = &["Water", "Ocean", "SurfaceWave", "WaveAmplitude", "Foam", "Ripple", "Disturb"];

const WATER: &[&str] = include!("legacy/water.rs");

/// Whether the program the title calls `name` (`CS_<name>_<its source's eight digits>`) is of
/// the water's simulation or surface.
fn is_water(name: &str) -> bool {
    let base = match name.rsplit_once('_') {
        Some((base, digits)) if digits.len() == 8 && digits.bytes().all(|b| b.is_ascii_hexdigit()) => base,
        _ => name,
    };
    WATER_WORDS.iter().any(|w| name.contains(w)) || WATER.iter().any(|w| *w == base || *w == name)
}

// acontese-float-forms:begin
/// Whether the program in `container` is the water's, whatever the form ([`super::floats`]).
pub(super) fn water(container: &[u8]) -> bool {
    title_name(container).is_some_and(is_water)
}

// acontese-float-forms:end
/// The title's name of the program in `container`, which holds it as `<name>_Wrapped`.
fn title_name(container: &[u8]) -> Option<&str> {
    const END: &[u8] = b"_Wrapped";
    let end = container.windows(END.len()).position(|w| w == END)?;
    let name = |b: &u8| b.is_ascii_alphanumeric() || *b == b'_';
    let start = container[..end].iter().rposition(|b| !name(b)).map_or(0, |i| i + 1);
    std::str::from_utf8(&container[start..end]).ok()
}

thread_local! {
    /// Whether the program being emitted on this thread keeps the whole guard ([`enter`]).
    static WHOLE: Cell<bool> = const { Cell::new(false) };
}

/// Restores what held before [`enter`] when dropped.
pub(super) struct Entered(bool);

impl Drop for Entered {
    fn drop(&mut self) {
        WHOLE.set(self.0);
    }
}

/// Until the result is dropped, [`lighter`] leaves the guard whole on this thread if the
/// program in `c` is the water's.
pub(super) fn enter(c: &Container) -> Entered {
    Entered(WHOLE.replace(form() >= 4 && title_name(c.raw).is_some_and(is_water)))
}

/// What a legacy product tests for zero.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Guard {
    /// Nothing: the plain product gives the same.
    Plain,
    /// Source 0: source 1 is never a zero with an infinity or NaN as source 0.
    First,
    /// Source 1, likewise.
    Second,
    Both,
}

type Class = u16;
// In the order of the numbers, which [`pick`] compares them by. A subnormal is a zero.
const NAN: Class = 1;
const NINF: Class = 2;
/// Under -1.
const NBIG: Class = 4;
const NONE: Class = 8;
/// Between -1 and 0.
const NPART: Class = 16;
const ZERO: Class = 32;
/// Between 0 and 1.
const PART: Class = 64;
const ONE: Class = 128;
/// Over 1.
const BIG: Class = 256;
const PINF: Class = 512;
const ALL: Class = 1023;
const NEG: Class = NBIG | NONE | NPART;
const POS: Class = PART | ONE | BIG;
const FINITE: Class = NEG | ZERO | POS;
const ODD: Class = NAN | NINF | PINF;

/// What values from outside the program may be.
#[derive(Debug, Clone, Copy)]
struct Loads {
    /// Constant buffers and user data.
    constants: Class,
    /// Interpolated and vertex attributes.
    attributes: Class,
    /// Buffers and global memory.
    buffers: Class,
    /// Textures and storage images.
    images: Class,
    /// Group-shared memory.
    shared: Class,
}

impl Loads {
    /// What `LARP_LEGACY_FORM=5` takes: an earlier program may have written anything to what
    /// vector instructions load. (A scalar load of such a buffer is not told from a constant.)
    const STRICT: Loads = Loads { constants: FINITE, attributes: FINITE, buffers: ALL, images: ALL, shared: ALL };
    /// What `LARP_LEGACY_FORM=4` takes: buffers and images hold numbers.
    const FORM4: Loads = Loads { buffers: FINITE, images: FINITE, ..Self::STRICT };
}

fn of_bits(x: u32) -> Class {
    let f = f32::from_bits(x);
    if f.is_nan() {
        NAN
    } else if f == 0.0 || f.is_subnormal() {
        ZERO
    } else if f == f32::INFINITY {
        PINF
    } else if f == f32::NEG_INFINITY {
        NINF
    } else {
        let size = if f.abs() > 1.0 {
            BIG
        } else if f.abs() == 1.0 {
            ONE
        } else {
            PART
        };
        if f > 0.0 { size } else { neg(size) }
    }
}

fn each(a: Class, f: impl Fn(Class) -> Class) -> Class {
    (0..10).map(|k| 1 << k).filter(|c| a & c != 0).fold(0, |r, c| r | f(c))
}

fn pairs(a: Class, b: Class, f: impl Fn(Class, Class) -> Class) -> Class {
    each(a, |x| each(b, |y| f(x, y)))
}

fn neg(a: Class) -> Class {
    each(a, |x| match x {
        NINF => PINF,
        NBIG => BIG,
        NONE => ONE,
        NPART => PART,
        PART => NPART,
        ONE => NONE,
        BIG => NBIG,
        PINF => NINF,
        x => x,
    })
}

fn abs(a: Class) -> Class {
    each(a, |x| if x & (NINF | NEG) != 0 { neg(x) } else { x })
}

fn add(a: Class, b: Class) -> Class {
    pairs(a, b, |x, y| match (x, y) {
        (NAN, _) | (_, NAN) | (PINF, NINF) | (NINF, PINF) => NAN,
        (PINF | NINF, _) => x,
        (_, PINF | NINF) => y,
        (ZERO, o) | (o, ZERO) => o,
        (PART, PART) => POS,
        (NPART, NPART) => NEG,
        _ if x & POS != 0 && y & POS != 0 => ONE | BIG,
        _ if x & NEG != 0 && y & NEG != 0 => NONE | NBIG,
        (ONE, NONE) | (NONE, ONE) => ZERO,
        (ONE, NPART) | (NPART, ONE) => PART | ONE,
        (NONE, PART) | (PART, NONE) => NPART | NONE,
        (PART, NPART) | (NPART, PART) => NPART | ZERO | PART,
        (BIG, NPART | NONE) | (NPART | NONE, BIG) => ZERO | POS,
        (NBIG, PART | ONE) | (PART | ONE, NBIG) => ZERO | NEG,
        _ => FINITE,
    })
}

/// A product; `legacy`: zero times anything is zero.
fn mul(a: Class, b: Class, legacy: bool) -> Class {
    pairs(a, b, |x, y| {
        let negative = (x & (NEG | NINF) != 0) != (y & (NEG | NINF) != 0);
        let size = match (abs(x), abs(y)) {
            (ZERO, _) | (_, ZERO) if legacy => ZERO,
            (NAN, _) | (_, NAN) | (ZERO, PINF) | (PINF, ZERO) => NAN,
            (ZERO, _) | (_, ZERO) => ZERO,
            (PINF, _) | (_, PINF) => PINF,
            (ONE, o) | (o, ONE) => o,
            (BIG, BIG) => BIG,
            (PART, PART) => ZERO | PART,
            _ => POS,
        };
        if negative { neg(size) } else { size }
    })
}

/// The product of a value and itself.
fn square(a: Class) -> Class {
    each(a, |x| mul(x, x, true))
}

/// The larger (`max`) or smaller: of a NaN and a number, the number.
fn pick(a: Class, b: Class, max: bool) -> Class {
    pairs(a, b, |x, y| match (x, y) {
        (NAN, o) | (o, NAN) => o,
        _ if max => x.max(y),
        _ => x.min(y),
    })
}

fn unary(name: &str, a: Class) -> Option<Class> {
    Some(match name {
        // (the sign of a zero is not followed)
        "v_rcp_f32" | "v_rcp_iflag_f32" => each(a, |x| {
            let size = match abs(x) {
                NAN => NAN,
                ZERO => return PINF | NINF,
                PINF => return ZERO,
                PART => ONE | BIG,
                ONE => ONE,
                _ => ZERO | PART | ONE,
            };
            if x & NEG != 0 { neg(size) } else { size }
        }),
        "v_rsq_f32" => each(a, |x| match x {
            ZERO => PINF | NINF,
            PART => ONE | BIG,
            ONE => ONE,
            BIG => PART | ONE,
            PINF => ZERO,
            _ => NAN,
        }),
        "v_sqrt_f32" => each(a, |x| match x {
            PART => PART | ONE,
            BIG => ONE | BIG,
            ZERO | ONE | PINF => x,
            _ => NAN,
        }),
        // (the host's logarithm and power of two are not exact around 1)
        "v_log_f32" => each(a, |x| match x {
            ZERO => NINF,
            PART => NEG | ZERO,
            ONE => NPART | ZERO | PART,
            BIG => ZERO | POS,
            PINF => PINF,
            _ => NAN,
        }),
        "v_exp_f32" => each(a, |x| match x {
            NAN => NAN,
            NINF => ZERO,
            NBIG | NONE | NPART => ZERO | PART | ONE,
            ZERO => POS,
            PART | ONE => ONE | BIG,
            BIG => ONE | BIG | PINF,
            _ => PINF,
        }),
        "v_sin_f32" | "v_cos_f32" => each(a, |x| if x & ODD != 0 { NAN } else { FINITE }),
        "v_fract_f32" => each(a, |x| if x & ODD != 0 { NAN } else { ZERO | PART }),
        "v_trunc_f32" | "v_floor_f32" | "v_ceil_f32" | "v_rndne_f32" => each(a, |x| match x {
            PART => ZERO | ONE,
            NPART => ZERO | NONE,
            BIG => ONE | BIG,
            NBIG => NONE | NBIG,
            x => x,
        }),
        _ => return None,
    })
}

fn saturated(a: Class) -> Class {
    each(a, |x| match x {
        PART => PART,
        ONE | BIG | PINF => ONE,
        _ => ZERO,
    })
}

/// What `x & mask` may be.
fn masked(x: Class, mask: u32) -> Class {
    if mask == 0x7FFF_FFFF {
        abs(x)
    } else {
        below(mask)
    }
}

/// What a number whose bits are all among those of `mask` may be.
fn below(mask: u32) -> Class {
    if mask & 0x7F80_0000 == 0 {
        ZERO
    } else if mask & 0x7F80_0000 == 0x7F80_0000 {
        ALL
    } else if mask >> 31 != 0 {
        FINITE
    } else {
        ZERO | POS
    }
}

/// Where an instruction stands: what runs it, for telling a register's new value from the
/// one lanes outside EXEC keep.
type At = (usize, Option<Bool>);

#[derive(Debug, Clone, Copy)]
struct Def {
    at: At,
    inst: usize,
}

struct Classes<'a> {
    p: &'a Program,
    defs: HashMap<Value, Def>,
    /// What the lanes that ran the instruction hold, and what any lane may hold.
    new: HashMap<Value, Class>,
    all: HashMap<Value, Class>,
    loads: Loads,
}

fn is_legacy(name: &str) -> bool {
    matches!(name, "v_mul_legacy_f32" | "v_mac_legacy_f32" | "v_mad_legacy_f32")
}

impl<'a> Classes<'a> {
    fn new(p: &'a Program, st: &Structured, loads: Loads) -> Self {
        let mut defs = HashMap::new();
        let (mut new, mut all) = (HashMap::new(), HashMap::new());
        for &(reg, v) in &p.inputs {
            let c = if matches!(reg, Reg::V(_)) { loads.attributes } else { loads.constants };
            all.insert(v, c);
        }
        for (b, block) in p.blocks.iter().enumerate() {
            for phi in &block.phis {
                all.insert(phi.value, 0);
            }
            for (i, inst) in block.insts.iter().enumerate() {
                for &(_, v) in &inst.writes {
                    defs.insert(v, Def { at: (b, st.guards[b][i]), inst: i });
                    new.insert(v, 0);
                    all.insert(v, 0);
                }
            }
        }
        let mut c = Self { p, defs, new, all, loads };
        while c.pass(st) {}
        c
    }

    fn pass(&mut self, st: &Structured) -> bool {
        let p = self.p;
        let mut changed = false;
        for (b, block) in p.blocks.iter().enumerate() {
            for phi in &block.phis {
                let c = phi.args.iter().fold(0, |c, a| c | self.any(*a));
                changed |= grow(&mut self.all, phi.value, c);
            }
            for (i, inst) in block.insts.iter().enumerate() {
                let at = (b, st.guards[b][i]);
                let dpp = matches!(&inst.fields, Fields::Valu(v) if v.dpp.is_some());
                for (k, &(reg, v)) in inst.writes.iter().enumerate() {
                    let c = self.result(inst, at, k, reg);
                    changed |= grow(&mut self.new, v, c);
                    // Lanes that did not run it keep the old value, or zero where that has
                    // no form (`Lower::kept`).
                    let kept = match inst.read(reg) {
                        Some(old) if matches!(reg, Reg::V(_)) && (at.1.is_some() || dpp) => self.any(old) | ZERO,
                        _ => 0,
                    };
                    changed |= grow(&mut self.all, v, c | kept);
                }
            }
        }
        changed
    }

    fn any(&self, v: Value) -> Class {
        self.all.get(&v).copied().unwrap_or(ALL)
    }

    /// The instruction that made `v`, if every lane at `at` that reads `v` ran it.
    fn made(&self, v: Value, at: At) -> Option<&'a Inst> {
        let d = self.defs.get(&v)?;
        let inst = &self.p.blocks[d.at.0].insts[d.inst];
        let dpp = matches!(&inst.fields, Fields::Valu(v) if v.dpp.is_some());
        (!dpp && (d.at.1.is_none() || d.at == at)).then_some(inst)
    }

    fn read(&self, v: Value, at: At) -> Class {
        match self.made(v, at) {
            Some(_) => self.new[&v],
            None => self.any(v),
        }
    }

    fn operand(&self, inst: &Inst, op: Operand, at: Option<At>) -> Class {
        let v = match op {
            Operand::Scalar { code: crate::gfx10::NULL, .. } => return ZERO,
            Operand::Scalar { code, .. } => inst.read(Reg::S(code)),
            Operand::Vector { reg, .. } => inst.read(Reg::V(reg)),
            Operand::Const(c) => return crate::resource::inline(c).map_or(ALL, of_bits),
            Operand::Literal(x) => return of_bits(x),
            Operand::Attr { .. } => None,
        };
        match (v, at) {
            (Some(v), Some(at)) => self.read(v, at),
            (Some(v), None) => self.any(v),
            _ => ALL,
        }
    }

    /// Float source `k` with its modifiers.
    fn source(&self, inst: &Inst, v: &Valu, k: usize, at: At) -> Class {
        let Some(&op) = v.src.get(k) else { return ALL };
        if v.opsel >> k & 1 != 0 || k < 2 && v.sdwa.is_some_and(|s| s.src_sel[k] != 6) {
            return ALL;
        }
        // (another lane's value: one that never got to the writer holds what was there before)
        if k == 0 && v.dpp.is_some() {
            return ALL;
        }
        let mut c = self.operand(inst, op, Some(at));
        if v.abs >> k & 1 != 0 {
            c = abs(c);
        }
        if v.neg >> k & 1 != 0 {
            c = neg(c);
        }
        c
    }

    /// The register dword source `k` is, whatever its sign.
    fn value(inst: &Inst, v: &Valu, k: usize) -> Option<Value> {
        if v.sdwa.is_some() || v.dpp.is_some() || v.opsel != 0 {
            return None;
        }
        match *v.src.get(k)? {
            Operand::Vector { reg, .. } => inst.read(Reg::V(reg)),
            Operand::Scalar { code, .. } if code != crate::gfx10::NULL => inst.read(Reg::S(code)),
            _ => None,
        }
    }

    /// Whether sources 0 and 1 are one value with one sign: a square.
    fn squares(inst: &Inst, v: &Valu) -> bool {
        Self::value(inst, v, 0).is_some_and(|x| Self::value(inst, v, 1) == Some(x))
            && v.neg & 1 == v.neg >> 1 & 1
            && v.abs & 1 == v.abs >> 1 & 1
    }

    fn factor(&self, inst: &Inst, v: &Valu, at: At, legacy: bool) -> Class {
        let (a, b) = (self.source(inst, v, 0, at), self.source(inst, v, 1, at));
        if Self::squares(inst, v) {
            return square(a);
        }
        let r = mul(a, b, legacy);
        // `x * rsq(x*x + ...)`: where `x` is not zero the root is finite, and where it is
        // zero a legacy product is zero.
        if legacy && (self.normalizes(inst, v, 0, at) || self.normalizes(inst, v, 1, at)) {
            return r & FINITE;
        }
        r
    }

    /// Whether source `k` is the reciprocal root of a sum holding the other source's square
    /// (or of that source itself), which is finite.
    fn normalizes(&self, inst: &Inst, v: &Valu, k: usize, at: At) -> bool {
        let (Some(root), Some(x)) = (Self::value(inst, v, k), Self::value(inst, v, 1 - k)) else {
            return false;
        };
        let Some(made) = self.made(root, at) else { return false };
        let Fields::Valu(r) = &made.fields else { return false };
        if made.name() != "v_rsq_f32" || r.clamp || r.omod != 0 || r.abs & 1 != 0 || r.neg & 1 != 0 {
            return false;
        }
        let Some(sum) = Self::value(made, r, 0) else { return false };
        let sum_class = self.read(sum, at);
        self.read(x, at) & ODD == 0
            && sum_class & !(ZERO | POS) == 0
            && (sum == x || self.holds_square(sum, x, at, 6))
    }

    /// Whether `sum` adds the square of `x` to values that are not negative.
    fn holds_square(&self, sum: Value, x: Value, at: At, depth: u32) -> bool {
        let Some(inst) = self.made(sum, at).filter(|_| depth > 0) else { return false };
        let Fields::Valu(v) = &inst.fields else { return false };
        if v.clamp || v.omod != 0 || v.sdwa.is_some() || v.dpp.is_some() {
            return false;
        }
        let up = |c: Class| c & !(ZERO | POS | PINF) == 0;
        let own = || Self::squares(inst, v) && Self::value(inst, v, 0) == Some(x);
        let deeper = |y: Option<Value>| y.is_some_and(|y| self.holds_square(y, x, at, depth - 1));
        match inst.name() {
            "v_mul_f32" | "v_mul_legacy_f32" => own(),
            "v_add_f32" => {
                let plain = v.abs & 3 == 0 && v.neg & 3 == 0;
                plain
                    && up(self.source(inst, v, 0, at))
                    && up(self.source(inst, v, 1, at))
                    && (deeper(Self::value(inst, v, 0)) || deeper(Self::value(inst, v, 1)))
            }
            name => {
                let Some(acc) = accumulates(name, v) else { return false };
                let (acc_class, acc_value) = self.accumulator(inst, v, acc, at);
                let product = self.factor(inst, v, at, is_legacy(name));
                up(acc_class) && up(product) && (own() || deeper(acc_value))
            }
        }
    }

    /// What a multiply-add adds: its class, and the register where that has no modifier.
    fn accumulator(&self, inst: &Inst, v: &Valu, from: Acc, at: At) -> (Class, Option<Value>) {
        match from {
            Acc::Source => {
                let plain = v.abs >> 2 & 1 == 0 && v.neg >> 2 & 1 == 0;
                (self.source(inst, v, 2, at), Self::value(inst, v, 2).filter(|_| plain))
            }
            Acc::Register(reg) => match inst.read(Reg::V(reg)) {
                Some(x) => (self.read(x, at), Some(x)),
                None => (ALL, None),
            },
        }
    }

    /// What write `k` of `inst`, of `reg`, may be in the lanes that run it.
    fn result(&self, inst: &Inst, at: At, k: usize, reg: Reg) -> Class {
        let name = inst.name();
        match &inst.fields {
            Fields::Smem { .. } => self.loads.constants,
            Fields::Buffer { lds: false, .. } => self.loads.buffers,
            Fields::Flat { lds: false, .. } if name.starts_with("global_") => self.loads.buffers,
            Fields::Image { .. } if !name.contains("bvh") => self.loads.images,
            Fields::Ds { gds: false, .. } => self.loads.shared,
            Fields::Vintrp { .. } if name.ends_with("_f32") => self.loads.attributes,
            Fields::Sop { src, .. } => match (name, src.as_slice(), reg) {
                ("s_mov_b32", [a], Reg::S(_)) => self.operand(inst, *a, Some(at)),
                ("s_cselect_b32", [a, b], Reg::S(_)) => {
                    self.operand(inst, *a, Some(at)) | self.operand(inst, *b, Some(at))
                }
                ("s_mov_b64", [Operand::Scalar { code, .. }], Reg::S(_)) if k < 2 => {
                    inst.read(Reg::S(code + k as u8)).map_or(ALL, |v| self.any(v))
                }
                _ => ALL,
            },
            Fields::Valu(v) => {
                let single = inst.writes.len() == 1 && v.carry.is_none();
                if !single || v.sdwa.is_some_and(|s| s.dst_sel != 6) || v.opsel >> 3 & 1 != 0 {
                    return ALL;
                }
                let mut c = self.valu(inst, name, v, at);
                if v.omod != 0 {
                    c = mul(c, of_bits([1.0f32, 2.0, 4.0, 0.5][usize::from(v.omod & 3)].to_bits()), false);
                }
                if v.clamp { saturated(c) } else { c }
            }
            _ => ALL,
        }
    }

    fn valu(&self, inst: &Inst, name: &str, v: &Valu, at: At) -> Class {
        let f = |k| self.source(inst, v, k, at);
        if let Some(c) = unary(name, f(0)) {
            return c;
        }
        if let Some(acc) = accumulates(name, v) {
            return add(self.factor(inst, v, at, is_legacy(name)), self.accumulator(inst, v, acc, at).0);
        }
        match name {
            "v_mov_b32" => f(0),
            // (of a lane of EXEC, which may not have run the writer; `v_readlane_b32` may read
            // one that never got there)
            "v_readfirstlane_b32" => {
                v.src.first().map_or(ALL, |a| self.operand(inst, *a, None) | ZERO)
            }
            "v_cndmask_b32" => f(0) | f(1),
            "v_add_f32" => add(f(0), f(1)),
            "v_sub_f32" => add(f(0), neg(f(1))),
            "v_subrev_f32" => add(neg(f(0)), f(1)),
            "v_mul_f32" | "v_mul_legacy_f32" => self.factor(inst, v, at, is_legacy(name)),
            "v_max_f32" => pick(f(0), f(1), true),
            "v_min_f32" => pick(f(0), f(1), false),
            "v_max3_f32" => pick(pick(f(0), f(1), true), f(2), true),
            "v_min3_f32" => pick(pick(f(0), f(1), false), f(2), false),
            // The middle one, or the least of the numbers where one is NaN.
            "v_med3_f32" => {
                let (a, b, c) = (f(0), f(1), f(2));
                let (lo, hi) = (pick(a, b, false), pick(a, b, true));
                let middle = pick(lo, pick(hi, c, false), true);
                let least = if (a | b | c) & NAN != 0 { pick(lo, c, false) } else { 0 };
                middle | least
            }
            "v_cvt_f32_i32" => FINITE & !(PART | NPART),
            "v_cvt_f32_u32" | "v_cvt_f32_ubyte0" | "v_cvt_f32_ubyte1" | "v_cvt_f32_ubyte2"
            | "v_cvt_f32_ubyte3" => ZERO | ONE | BIG,
            "v_cubeid_f32" | "v_cubesc_f32" | "v_cubetc_f32" | "v_cubema_f32"
                if (f(0) | f(1) | f(2)) & ODD == 0 =>
            {
                FINITE
            }
            "v_and_b32" => match (v.src.first().and_then(bits), v.src.get(1).and_then(bits)) {
                (Some(m), _) => masked(f(1), m),
                (_, Some(m)) => masked(f(0), m),
                _ => ALL,
            },
            // (bits of no exponent stay so)
            "v_or_b32" | "v_or3_b32" if (0..v.src.len()).all(|k| f(k) & !ZERO == 0) => {
                (0..v.src.len()).fold(0, |c, k| c | f(k))
            }
            "v_lshrrev_b32" => match v.src.first().and_then(bits) {
                Some(by) => below(u32::MAX >> (by & 31)),
                None => ALL,
            },
            "v_bfe_u32" => match v.src.get(2).and_then(bits) {
                Some(width) => below(((1u64 << (width & 31)) - 1) as u32),
                None => ALL,
            },
            // The sign bit turned.
            "v_xor_b32" => match (v.src.first(), v.src.get(1)) {
                (Some(Operand::Literal(0x8000_0000)), _) => neg(f(1)),
                (_, Some(Operand::Literal(0x8000_0000))) => neg(f(0)),
                _ => ALL,
            },
            _ => ALL,
        }
    }

    /// How the product of `inst` is to be guarded: by what zero can meet an infinity or NaN.
    fn guard(&self, inst: &Inst, v: &Valu, at: At) -> Guard {
        let (a, b) = (self.source(inst, v, 0, at), self.source(inst, v, 1, at));
        // (nothing reaches it: not proved)
        if a == 0 || b == 0 {
            return Guard::Both;
        }
        match (a & ZERO != 0 && b & ODD != 0, b & ZERO != 0 && a & ODD != 0) {
            (true, true) => Guard::Both,
            (true, false) => Guard::First,
            (false, true) => Guard::Second,
            (false, false) => Guard::Plain,
        }
    }
}

/// The bits of a constant operand.
fn bits(op: &Operand) -> Option<u32> {
    match *op {
        Operand::Const(c) => crate::resource::inline(c),
        Operand::Literal(x) => Some(x),
        _ => None,
    }
}

#[derive(Debug, Clone, Copy)]
enum Acc {
    Source,
    Register(u8),
}

/// For `a * b + c`: where `c` is.
fn accumulates(name: &str, v: &Valu) -> Option<Acc> {
    match name {
        "v_mad_f32" | "v_madak_f32" | "v_madmk_f32" | "v_mad_legacy_f32" | "v_fma_f32" | "v_fmaak_f32"
        | "v_fmamk_f32" => Some(Acc::Source),
        "v_mac_f32" | "v_mac_legacy_f32" | "v_fmac_f32" => match v.dst {
            Some(Operand::Vector { reg, .. }) => Some(Acc::Register(reg)),
            _ => None,
        },
        _ => None,
    }
}

fn grow(to: &mut HashMap<Value, Class>, v: Value, c: Class) -> bool {
    let old = to.entry(v).or_insert(0);
    let grown = *old | c;
    std::mem::replace(old, grown) != grown
}

/// [`guards`] as [`form`] asks: nothing where it is none of the selective ones.
pub(super) fn lighter(p: &Program, st: &Structured) -> HashMap<Value, Guard> {
    match form() {
        _ if WHOLE.get() => HashMap::new(),
        4 => guards(p, st, Loads::FORM4),
        5 => guards(p, st, Loads::STRICT),
        _ => HashMap::new(),
    }
}

/// The legacy products of `p`, by their result, that need less than the whole guard.
fn guards(p: &Program, st: &Structured, loads: Loads) -> HashMap<Value, Guard> {
    if !p.blocks.iter().flat_map(|b| &b.insts).any(|i| is_legacy(i.name())) {
        return HashMap::new();
    }
    let classes = Classes::new(p, st, loads);
    let mut lighter = HashMap::new();
    for (b, block) in p.blocks.iter().enumerate() {
        for (i, inst) in block.insts.iter().enumerate().filter(|(_, i)| is_legacy(i.name())) {
            if let (Fields::Valu(v), &[(_, w)]) = (&inst.fields, inst.writes.as_slice()) {
                let guard = classes.guard(inst, v, (b, st.guards[b][i]));
                if guard != Guard::Both {
                    lighter.insert(w, guard);
                }
            }
        }
    }
    lighter
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    const FREE: Loads = Loads { constants: FINITE, attributes: FINITE, buffers: FINITE, images: FINITE, shared: FINITE };
    const UNKNOWN: Loads = Loads { constants: ALL, attributes: ALL, buffers: ALL, images: ALL, shared: ALL };

    #[test]
    fn the_water_by_name() {
        for name in [
            "CS_SurfaceWaveSimUpdate_d1cc4743",
            "VS_RasterizeWaterIndirectHW_WithLODStitching_81fb48ad",
            "VS_RasterizeWaterProxyIndirectHW_MeshBased_Meshlets_2a025109",
            "CS_InverseFFT_X_16c3ce9c",
            // another build of the title has other digits
            "CS_InverseFFT_X_00000000",
            "CS_PreSim_323cc49d",
            "VS_RasterizeQuad_51373bb1",
            "PS_32d57a7a",
        ] {
            assert!(is_water(name), "{name}");
        }
        for name in [
            // the same name in a source that is not the water's
            "VS_RasterizeQuad_b34e43dc",
            "VS_OrthographicRasterize_MeshBased_Meshlets_b78458d1",
            "CS_Gather_Classified_18_255b235d",
            "CS_ScreenProbes_TemporalResolve_ReflectiveCaustics_757be8ff",
            "CS_CompressUnderwaterMaskSingleRender_279cfca5",
            "TL_PS_PBR_MATERIAL_SKIN_UNDERWATER_d91a9f83",
            "CS_TemporalResolve1_Alpha_68979fba",
            "PS_InverseFFT_X_16c3ce9c",
            "PS",
            "",
        ] {
            assert!(!is_water(name), "{name}");
        }
        assert!(WATER.iter().all(|w| !WATER_WORDS.iter().any(|p| w.contains(p))), "an entry a word takes already");
        let mut once = WATER.to_vec();
        once.sort_unstable();
        once.dedup();
        assert_eq!(once.len(), WATER.len());
    }

    #[test]
    fn the_name_in_a_container() {
        assert_eq!(title_name(b"\x01\0CS_PreSim_323cc49d_Wrapped\0x_Wrapped"), Some("CS_PreSim_323cc49d"));
        assert_eq!(title_name(b"CS_A_Wrapped"), Some("CS_A"));
        assert_eq!(title_name(b"no name"), None);
    }

    #[test]
    fn the_form_read() {
        assert_eq!([None, Some("2"), Some(" 2 "), Some("x"), Some("9"), Some("")].map(parse), [2; 6]);
        assert_eq!([Some("0"), Some("1"), Some("3"), Some("4"), Some("5")].map(parse), [0, 1, 3, 4, 5]);
    }

    /// Values of every class, the arithmetic of none of which overflows.
    const VALUES: [f32; 27] = [
        f32::NAN, f32::NEG_INFINITY, -1e15, -3.5, -1.000_000_1, -1.0, -0.999_999_94, -0.25, -1e-12, -0.0, 0.0, 1e-30, 1e-12,
        0.25, 0.5, 0.75, 0.999_999_94, 1.0, 1.000_000_1, 1.5, 2.0, 7.0, 90.0, 127.5, 1e15, 1e18, f32::INFINITY,
    ];

    fn of(x: f32) -> Class {
        of_bits(x.to_bits())
    }

    fn holds(what: &str, made: Class, x: f32) {
        assert!(made & of(x) != 0, "{what} gives {x}, not among {made:010b}");
    }

    fn legacy(a: f32, b: f32) -> f32 {
        if a == 0.0 || b == 0.0 { 0.0 } else { a * b }
    }

    #[test]
    fn every_operation_holds_what_floats_give() {
        for a in VALUES {
            holds("neg", neg(of(a)), -a);
            holds("abs", abs(of(a)), a.abs());
            holds("square", square(of(a)), legacy(a, a));
            let sat = if a.is_nan() { 0.0 } else { a.clamp(0.0, 1.0) };
            holds("saturate", saturated(of(a)), sat);
            let odd = !a.is_finite();
            for (name, x) in [
                ("v_rcp_f32", 1.0 / a),
                ("v_rsq_f32", 1.0 / a.sqrt()),
                ("v_sqrt_f32", a.sqrt()),
                ("v_log_f32", a.log2()),
                ("v_exp_f32", a.exp2()),
                ("v_sin_f32", a.sin()),
                ("v_cos_f32", a.cos()),
                ("v_fract_f32", if odd { f32::NAN } else { (a - a.floor()).min(f32::from_bits(0x3F7F_FFFF)) }),
                ("v_trunc_f32", a.trunc()),
                ("v_floor_f32", a.floor()),
                ("v_ceil_f32", a.ceil()),
                ("v_rndne_f32", a.round_ties_even()),
            ] {
                holds(name, unary(name, of(a)).unwrap(), x);
            }
            for b in VALUES {
                holds("add", add(of(a), of(b)), a + b);
                holds("mul", mul(of(a), of(b), false), a * b);
                holds("legacy mul", mul(of(a), of(b), true), legacy(a, b));
                holds("max", pick(of(a), of(b), true), a.max(b));
                holds("min", pick(of(a), of(b), false), a.min(b));
                // What the guard is for: without it the product differs (but for a zero's sign).
                let (x, y) = (legacy(a, b), a * b);
                let same = x == y || x.is_nan() && y.is_nan();
                let meets = of(a) & ZERO != 0 && of(b) & ODD != 0 || of(b) & ZERO != 0 && of(a) & ODD != 0;
                assert!(same || meets, "{a} x {b}");
                // and with one factor tested, where the other is not the zero of the pair
                if !(of(b) & ZERO != 0 && of(a) & ODD != 0) {
                    let one = if a == 0.0 { 0.0 } else { a * b };
                    assert!(one == x || one.is_nan() && x.is_nan(), "{a} x {b}");
                }
            }
        }
    }

    #[test]
    fn bits_under_a_mask_hold_what_the_mask_lets_through() {
        for mask in [0u32, 1, 0xFFFF, 0x007F_FFFF, 0x00FF_FFFF, 0x3FFF_FFFF, 0x7F00_0000, 0x7FFF_FFFF, 0x807F_FFFF, 0xBFFF_FFFF, u32::MAX] {
            for seed in 0..4096u32 {
                let x = seed.wrapping_mul(0x9E37_79B9) ^ seed << 20;
                holds("and", masked(of_bits(x), mask), f32::from_bits(x & mask));
                holds("below", below(mask), f32::from_bits(x & mask));
            }
        }
    }

    const fn vop1(op: u32, vdst: u32, src0: u32) -> u32 {
        0x7E00_0000 | vdst << 17 | op << 9 | src0
    }
    const fn vop2(op: u32, vdst: u32, src0: u32, vsrc1: u32) -> u32 {
        op << 25 | vdst << 17 | vsrc1 << 9 | src0
    }
    const fn vop3(op: u32, vdst: u32, clamp: bool, src: [u32; 3]) -> [u32; 2] {
        [0xD400_0000 | op << 16 | (clamp as u32) << 15 | vdst, src[2] << 18 | src[1] << 9 | src[0]]
    }
    const fn v(n: u32) -> u32 {
        256 + n
    }
    const K1: u32 = 242;
    const END: u32 = 0xBF81_0000;
    const RCP: u32 = 0x2A;
    const RSQ: u32 = 0x2E;
    const MUL_LEGACY: u32 = 7;
    const MAX: u32 = 0x10;

    /// The guard of the last legacy product of `words`.
    fn guarded(words: &[u32], names: &[&str], loads: Loads) -> Guard {
        let code: Vec<u8> = words.iter().flat_map(|w| w.to_le_bytes()).collect();
        let read: Vec<_> = crate::gfx10::decode(&code).unwrap().iter().map(|i| i.name().unwrap()).collect();
        assert_eq!(read, names);
        let p = crate::ir::build(&code, true, 8).unwrap();
        let st = crate::structure::structure(&p).unwrap();
        let last = p.blocks.iter().flat_map(|b| &b.insts).filter(|i| is_legacy(i.name())).last().unwrap();
        guards(&p, &st, loads).get(&last.writes[0].1).copied().unwrap_or(Guard::Both)
    }

    fn goes_plain(words: &[u32], names: &[&str], loads: Loads) -> bool {
        guarded(words, names, loads) == Guard::Plain
    }

    #[test]
    fn one_factor_is_tested_where_only_it_can_be_the_zero() {
        // v1 = 1 / v1 may be an infinity and zero (of an infinity only: v1 is finite), v0 is finite
        let w = [vop1(RCP, 1, v(1)), vop2(MUL_LEGACY, 2, v(0), 1), END];
        let n = ["v_rcp_f32", "v_mul_legacy_f32", "s_endpgm"];
        assert_eq!(guarded(&w, &n, FREE), Guard::First);
        let w = [vop1(RCP, 1, v(1)), vop2(MUL_LEGACY, 2, v(1), 0), END];
        assert_eq!(guarded(&w, &n, FREE), Guard::Second);
        assert_eq!(guarded(&w, &n, UNKNOWN), Guard::Both);
    }

    #[test]
    fn a_product_of_finite_values_is_plain_and_of_unknown_ones_is_not() {
        let w = [vop2(MUL_LEGACY, 2, v(0), 1), END];
        let n = ["v_mul_legacy_f32", "s_endpgm"];
        assert!(goes_plain(&w, &n, FREE));
        assert!(!goes_plain(&w, &n, UNKNOWN));
        // a finite constant that is not zero: whatever the other factor is
        let w = [vop2(MUL_LEGACY, 2, 244, 1), END];
        assert!(goes_plain(&w, &n, UNKNOWN));
        // zero times anything keeps it
        let w = [vop2(MUL_LEGACY, 2, 128, 1), END];
        assert!(!goes_plain(&w, &n, UNKNOWN));
    }

    #[test]
    fn a_reciprocal_keeps_the_guard_unless_its_source_is_never_zero() {
        let w = [vop1(RCP, 1, v(1)), vop2(MUL_LEGACY, 2, v(0), 1), END];
        assert!(!goes_plain(&w, &["v_rcp_f32", "v_mul_legacy_f32", "s_endpgm"], FREE));
        let w = [vop2(MAX, 1, K1, 1), vop1(RCP, 1, v(1)), vop2(MUL_LEGACY, 2, v(0), 1), END];
        assert!(goes_plain(&w, &["v_max_f32", "v_rcp_f32", "v_mul_legacy_f32", "s_endpgm"], FREE));
    }

    #[test]
    fn a_saturated_value_is_finite_whatever_made_it() {
        // v_mul_f32 clamp: v1 = saturate(1 / v1)
        let [a, b] = vop3(0x108, 1, true, [K1, v(1), 0]);
        let w = [vop1(RCP, 1, v(1)), a, b, vop2(MUL_LEGACY, 2, v(0), 1), END];
        let n = ["v_rcp_f32", "v_mul_f32", "v_mul_legacy_f32", "s_endpgm"];
        assert!(goes_plain(&w, &n, FREE));
        let [a, b] = vop3(0x108, 1, false, [K1, v(1), 0]);
        let w = [vop1(RCP, 1, v(1)), a, b, vop2(MUL_LEGACY, 2, v(0), 1), END];
        assert!(!goes_plain(&w, &n, FREE));
    }

    #[test]
    fn a_normalized_vector_is_guarded_once_and_finite_after() {
        let [a, b] = vop3(0x140, 3, false, [v(1), v(1), v(3)]);
        let start = [vop2(MUL_LEGACY, 3, v(0), 0), a, b, vop1(RSQ, 3, v(3)), vop2(MUL_LEGACY, 4, v(0), 3)];
        let n = ["v_mul_legacy_f32", "v_mad_legacy_f32", "v_rsq_f32", "v_mul_legacy_f32"];
        let with = |more: &[u32]| [&start[..], more].concat();
        assert!(!goes_plain(&with(&[END]), &[&n[..], &["s_endpgm"]].concat(), FREE));
        let more = [&n[..], &["v_mul_legacy_f32", "s_endpgm"]].concat();
        assert!(goes_plain(&with(&[vop2(MUL_LEGACY, 5, v(4), 2), END]), &more, FREE));
        // v2 is not in the sum: v2 * rsq(...) may be an infinity
        let other = [&start[..4], &[vop2(MUL_LEGACY, 4, v(2), 3), vop2(MUL_LEGACY, 5, v(4), 2), END]].concat();
        assert!(!goes_plain(&other, &more, FREE));
    }

    #[test]
    fn lanes_outside_exec_keep_what_the_register_held() {
        // v1 = 1 / v1; if (v0 == v2) v1 = 1.0; v3 = v0 * v1 (after the lanes meet again)
        let cmp = 0x7C00_0000 | 0x02 << 17 | 2 << 9 | v(0);
        let save = 0xBE80_0000 | 4 << 16 | 0x24 << 8 | 106;
        let restore = 0xBE80_0000 | 126 << 16 | 0x04 << 8 | 4;
        let mov = vop1(1, 1, K1);
        let product = vop2(MUL_LEGACY, 3, v(0), 1);
        let n = ["v_rcp_f32", "v_cmp_eq_f32", "s_and_saveexec_b64", "v_mov_b32"];
        let w = [vop1(RCP, 1, v(1)), cmp, save, mov, restore, product, END];
        let after = [&n[..], &["s_mov_b64", "v_mul_legacy_f32", "s_endpgm"]].concat();
        assert!(!goes_plain(&w, &after, FREE));
        // where only the lanes that took the move multiply, it is 1.0
        let w = [vop1(RCP, 1, v(1)), cmp, save, mov, product, restore, END];
        let inside = [&n[..], &["v_mul_legacy_f32", "s_mov_b64", "s_endpgm"]].concat();
        assert!(goes_plain(&w, &inside, FREE));
    }

    /// The share of guards kept under each belief about loads, over the containers of the
    /// folder `LARP_LEGACY_STATS`.
    #[test]
    #[ignore = "reads title containers from LARP_LEGACY_STATS"]
    fn guards_kept() {
        let dir = std::env::var("LARP_LEGACY_STATS").unwrap();
        let policies = [("nada confiado", UNKNOWN), ("FORM=5", Loads::STRICT), ("FORM=4", Loads::FORM4), ("tudo", FREE)];
        let mut kinds: std::collections::BTreeMap<String, (usize, usize, [[usize; 2]; 4])> = Default::default();
        let mut origins: std::collections::BTreeMap<(String, String), usize> = Default::default();
        let each = std::env::var_os("LARP_LEGACY_EACH").is_some();
        for e in std::fs::read_dir(dir).unwrap() {
            let path = e.unwrap().path();
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            let Some(stem) = name.strip_suffix(".cdxil") else { continue };
            let Ok(data) = std::fs::read(&path) else { continue };
            let Ok(c) = crate::Container::parse(&data) else { continue };
            let Ok(native) = super::super::translated_program(&c) else { continue };
            let Ok(p) = crate::spill::build(&native) else { continue };
            let Ok(st) = crate::structure::structure(&p) else { continue };
            let total = p.blocks.iter().flat_map(|b| &b.insts).filter(|i| {
                let Fields::Valu(v) = &i.fields else { return false };
                is_legacy(i.name()) && !Classes::squares(i, v)
            }).count();
            let kept = policies.map(|(_, l)| {
                let lighter = guards(&p, &st, l);
                let mut n = [0; 2];
                for i in p.blocks.iter().flat_map(|b| &b.insts) {
                    let Fields::Valu(v) = &i.fields else { continue };
                    if is_legacy(i.name()) && !Classes::squares(i, v) {
                        match lighter.get(&i.writes[0].1) {
                            None | Some(Guard::Both) => n[0] += 1,
                            Some(Guard::Plain) => {}
                            _ => n[1] += 1,
                        }
                    }
                }
                n
            });
            let kind = if each { name.clone() } else { stem.rsplit('.').next().unwrap().to_owned() };
            let k = kinds.entry(kind.clone()).or_default();
            k.0 += 1;
            k.1 += total;
            for (a, b) in k.2.iter_mut().zip(kept) {
                a[0] += b[0];
                a[1] += b[1];
            }
            for (policy, l) in [policies[1], policies[2]] {
                let cl = Classes::new(&p, &st, l);
                for (b, block) in p.blocks.iter().enumerate() {
                    for (i, inst) in block.insts.iter().enumerate().filter(|(_, i)| is_legacy(i.name())) {
                        let Fields::Valu(v) = &inst.fields else { continue };
                        let at = (b, st.guards[b][i]);
                        if Classes::squares(inst, v) || cl.guard(inst, v, at) == Guard::Plain {
                            continue;
                        }
                        let kind = if each { "todos".to_owned() } else { kind.clone() };
                        for o in cl.origins(inst) {
                            *origins.entry((format!("{policy} {kind}"), o)).or_default() += 1;
                        }
                    }
                }
            }
        }
        println!("{:<42} progs protecoes {}", "tipo", policies.map(|p| p.0).join(" | "));
        for (k, (n, total, kept)) in kinds {
            let share = kept.map(|x| x.map(|x| format!("{:.1}", 100.0 * x as f64 / total.max(1) as f64)).join("+")).join(" | ");
            println!("{k:<42} {n} {total} {share}");
        }
        let mut origins: Vec<_> = origins.into_iter().collect();
        origins.sort_by(|a, b| a.0.0.cmp(&b.0.0).then(b.1.cmp(&a.1)));
        let mut last = (String::new(), 0);
        for ((k, o), n) in origins {
            last = if last.0 == k { (k.clone(), last.1 + 1) } else { (k.clone(), 0) };
            if last.1 < 45 {
                println!("  {k}: {o} {n}");
            }
        }
    }

    impl Classes<'_> {
        /// The instructions an infinity or NaN among the factors of `inst` comes from.
        fn origins(&self, inst: &Inst) -> HashSet<String> {
            let (mut out, mut seen) = (HashSet::new(), HashSet::new());
            let mut todo: Vec<Value> = inst.reads.iter().map(|r| r.1).collect();
            if let Fields::Valu(v) = &inst.fields {
                todo = (0..2).filter_map(|k| Self::value(inst, v, k)).collect();
            }
            let phis: HashMap<Value, &Vec<Value>> =
                self.p.blocks.iter().flat_map(|b| &b.phis).map(|f| (f.value, &f.args)).collect();
            while let Some(v) = todo.pop() {
                if self.any(v) & ODD == 0 || !seen.insert(v) {
                    continue;
                }
                if let Some(args) = phis.get(&v) {
                    todo.extend(args.iter());
                    continue;
                }
                let Some(d) = self.defs.get(&v) else {
                    out.insert("entrada".into());
                    continue;
                };
                let i = &self.p.blocks[d.at.0].insts[d.inst];
                let from: Vec<Value> = match &i.fields {
                    Fields::Valu(v) => (0..if i.name() == "v_cndmask_b32" { 2 } else { 3 })
                        .filter_map(|k| Self::value(i, v, k))
                        .chain(i.read(i.writes[0].0).filter(|_| d.at.1.is_some() || accumulates(i.name(), v).is_some()))
                        .filter(|v| self.any(*v) & ODD != 0)
                        .collect(),
                    _ => Vec::new(),
                };
                let passes = matches!(i.name(), "v_mov_b32" | "v_cndmask_b32" | "v_add_f32" | "v_sub_f32" | "v_subrev_f32" | "v_mul_f32" | "v_max_f32" | "v_min_f32" | "v_max3_f32" | "v_min3_f32" | "v_med3_f32")
                    || is_legacy(i.name())
                    || matches!(&i.fields, Fields::Valu(v) if accumulates(i.name(), v).is_some());
                if passes && !from.is_empty() {
                    todo.extend(from);
                } else {
                    let of = match &i.fields {
                        Fields::Valu(v) => (0..v.src.len().min(3))
                            .map(|k| match v.src[k] {
                                Operand::Literal(x) => format!("#{x:x}"),
                                Operand::Const(x) => format!("c{x}"),
                                _ => self.source(i, v, k, d.at).to_string(),
                            })
                            .collect::<Vec<_>>()
                            .join(","),
                        _ => String::new(),
                    };
                    out.insert(format!("{}({of})", i.name()));
                }
            }
            out
        }
    }
}
// acontese-legacy-form:end
