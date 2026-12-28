// acontese-float-forms:begin
//! Two shorter forms of what the lowering emits around floats, each behind a switch of its own,
//! both off unless set to `1`:
//!
//! - `LARP_F16_SHORT`: an f32 narrowed to a half in 24 operations (22 toward zero) instead of
//!   43 (`Lower::f16_short` for `Lower::f16_bits`): the same bits for every f32. The sequence
//!   is PKMNPlatin/vodka-amd's (GPL-3.0-or-later, `emit/f16native.rs`), there on by default.
//! - `LARP_GCN_FLOAT`: maximum, minimum and the f32 fraction as the host's own instruction
//!   gives them, without the guards for a pair of zeros and for a fraction that rounds to 1.
//!   Right only where the host orders -0 below +0 and keeps a fraction under 1, as GCN does.
//!   The fraction of a half keeps its guard: 1 - 2^-24, right in an f32, rounds to 1 in a half.
//!
//! - `LARP_F16_NATIVE`: the same narrowing as the card's own instruction (`Lower::f16_native`),
//!   through native 16-bit types. For RADV, whose conversions round as the console's.
//! - `LARP_F16_ALU`: 16-bit arithmetic done on native halves (`Lower::valu16_native`), where
//!   it is otherwise widened, done on f32s and narrowed.
//! - `LARP_LEGACY_NATIVE`: a legacy product in the form Mesa makes `v_mul_legacy_f32` of.
//!
//! The two native ones give the same bits, so the water's programs take them too.
//! The water's programs (`legacy::is_water`) take neither of the first two, whatever `LARP_LEGACY_FORM`: what they
//! are emitted as is the same with both switches off and on.
//!
//! The marks keep all of it out of the sources the translation cache keys on (`larp-gpu`
//! `shader_cache`): with both switches off nothing between them may change what is emitted.
//! With one on, the key takes both and all of the sources.

use std::cell::Cell;

use crate::dxbc::Container;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) struct Forms {
    pub f16_short: bool,
    pub gcn: bool,
    pub native: bool,
    pub legacy: bool,
    pub alu: bool,
}

/// Only `1` turns a switch on.
fn on(value: Option<&str>) -> bool {
    value.is_some_and(|v| v.trim() == "1")
}

fn set() -> Forms {
    static SET: std::sync::OnceLock<Forms> = std::sync::OnceLock::new();
    *SET.get_or_init(|| {
        let read = |name| on(std::env::var(name).ok().as_deref());
        Forms {
            f16_short: read("LARP_F16_SHORT"),
            gcn: read("LARP_GCN_FLOAT"),
            native: read("LARP_F16_NATIVE"),
            legacy: read("LARP_LEGACY_NATIVE"),
            alu: read("LARP_F16_ALU"),
        }
    })
}

/// What the translation cache's key takes: nothing with both off.
pub fn key() -> Option<Vec<u8>> {
    let f = set();
    let mut k = vec![u8::from(f.f16_short), u8::from(f.gcn)];
    if f.native || f.legacy || f.alu {
        k.extend([u8::from(f.native), u8::from(f.legacy), u8::from(f.alu)]);
    }
    (f != Forms::default()).then_some(k)
}

thread_local! {
    /// The forms of the program being emitted on this thread ([`enter`]).
    static NOW: Cell<Forms> = const { Cell::new(Forms { f16_short: false, gcn: false, native: false, legacy: false, alu: false }) };
}

/// Restores what held before [`enter`] when dropped.
pub(super) struct Entered(Forms);

impl Drop for Entered {
    fn drop(&mut self) {
        NOW.set(self.0);
    }
}

/// Until the result is dropped, the program in `c` is emitted on this thread in the forms set.
pub(super) fn enter(c: &Container) -> Entered {
    let f = set();
    #[cfg(test)]
    let f = tests::FORCED.get().unwrap_or(f);
    let water = super::legacy::water(c.raw);
    enter_forms(if water { Forms { f16_short: false, gcn: false, ..f } } else { f })
}

pub(super) fn enter_forms(f: Forms) -> Entered {
    Entered(NOW.replace(f))
}

pub(super) fn now() -> Forms {
    NOW.get()
}

/// The two narrowings operation for operation as the lowering emits them (that they are is
/// checked on the emitted code, `lower::float_forms_tests`), to run on every f32.
#[cfg(test)]
pub(super) mod model {
    pub fn emulated(x: u32, rtz: bool) -> u32 {
        let sign = x >> 16 & 0x8000;
        let a = x & 0x7FFF_FFFF;
        let rebased = a.wrapping_sub(0x3800_0000);
        let normal =
            if rtz { rebased >> 13 } else { rebased.wrapping_add(0xFFF).wrapping_add(rebased >> 13 & 1) >> 13 };
        let normal = if normal >= 0x7C00 { if rtz { 0x7BFF } else { 0x7C00 } } else { normal };
        let normal = if a == 0x7F80_0000 { 0x7C00 } else { normal };
        let e = a >> 23;
        let s = 126u32.wrapping_sub(e);
        let s = if s > 31 { 31 } else { s };
        let mant = if e == 0 { 0 } else { a & 0x7F_FFFF | 0x80_0000 };
        let q = mant.wrapping_shr(s);
        let den = if rtz {
            q
        } else {
            let s1 = s.wrapping_sub(1);
            let half = mant.wrapping_shr(s1) & 1;
            let rest = u32::from(mant & 1u32.wrapping_shl(s1).wrapping_sub(1) != 0);
            q.wrapping_add(half & (rest | q & 1))
        };
        let r = if a < 0x3880_0000 { den } else { normal };
        let r = if a > 0x7F80_0000 { a >> 13 & 0x3FF | 0x7E00 } else { r };
        r | sign
    }

    pub fn short(x: u32, rtz: bool) -> u32 {
        let sign = x >> 16 & 0x8000;
        let a = x & 0x7FFF_FFFF;
        let rebased = a.wrapping_sub(0x3800_0000);
        let normal =
            if rtz { rebased >> 13 } else { rebased.wrapping_add(0xFFF).wrapping_add(rebased >> 13 & 1) >> 13 };
        let normal = if normal >= 0x7C00 { if rtz { 0x7BFF } else { 0x7C00 } } else { normal };
        let normal = if rtz && a == 0x7F80_0000 { 0x7C00 } else { normal };
        let f = f32::from_bits(a.wrapping_add(0x0C00_0000));
        let den = (if rtz { f.trunc() } else { f.round_ties_even() }) as u32;
        let r = if a < 0x3880_0000 { den } else { normal };
        let r = if a > 0x7F80_0000 { a >> 13 & 0x3FF | 0x7E00 } else { r };
        r | sign
    }
}

#[cfg(test)]
mod tests {
    use super::model::{emulated, short};
    use super::*;

    thread_local! {
        /// What [`enter`] takes for the switches on this thread, if anything.
        pub(in super::super) static FORCED: Cell<Option<Forms>> = const { Cell::new(None) };
    }

    #[test]
    fn both_are_off_unless_one() {
        for v in [None, Some(""), Some("0"), Some("off"), Some("2"), Some("true"), Some("x")] {
            assert!(!on(v), "{v:?}");
        }
        assert!(on(Some("1")) && on(Some(" 1 ")));
        assert_eq!(now(), Forms::default());
        {
            let _forms = enter_forms(Forms { f16_short: true, ..Forms::default() });
            assert!(now().f16_short && !now().gcn);
        }
        assert_eq!(now(), Forms::default());
    }

    /// The edges, by value: (f32, to nearest even, toward zero).
    #[test]
    fn the_edges_of_a_half() {
        let edges: &[(&str, u32, u32, u32)] = &[
            ("zero", 0, 0, 0),
            ("infinity", 0x7F80_0000, 0x7C00, 0x7C00),
            ("quiet NaN", 0x7FC0_0000, 0x7E00, 0x7E00),
            ("signalling NaN, low payload", 0x7F80_0001, 0x7E00, 0x7E00),
            ("NaN, payload kept", 0x7FAA_A000, 0x7F55, 0x7F55),
            ("NaN, every bit", 0x7FFF_FFFF, 0x7FFF, 0x7FFF),
            ("one", 0x3F80_0000, 0x3C00, 0x3C00),
            ("65504, the largest half", 65504f32.to_bits(), 0x7BFF, 0x7BFF),
            ("just over 65504", 65504f32.to_bits() + 1, 0x7BFF, 0x7BFF),
            ("just under 65520", 65520f32.to_bits() - 1, 0x7BFF, 0x7BFF),
            ("65520, the tie to infinity", 65520f32.to_bits(), 0x7C00, 0x7BFF),
            ("65536", 65536f32.to_bits(), 0x7C00, 0x7BFF),
            ("the largest f32", f32::MAX.to_bits(), 0x7C00, 0x7BFF),
            ("2^-14, the least normal half", 0x3880_0000, 0x0400, 0x0400),
            ("just under 2^-14", 0x387F_FFFF, 0x0400, 0x03FF),
            ("the largest denormal half", 0x387F_C000, 0x03FF, 0x03FF),
            ("the tie under 2^-14", 0x387F_E000, 0x0400, 0x03FF),
            ("2^-24, the least half", 0x3380_0000, 0x0001, 0x0001),
            ("just under 2^-24", 0x337F_FFFF, 0x0001, 0x0000),
            ("2^-25, the tie to zero", 0x3300_0000, 0x0000, 0x0000),
            ("just over 2^-25", 0x3300_0001, 0x0001, 0x0000),
            ("just under 2^-25", 0x32FF_FFFF, 0x0000, 0x0000),
            ("3 * 2^-25, the tie to even up", 0x33C0_0000, 0x0002, 0x0001),
            ("5 * 2^-25, the tie to even down", 0x3420_0000, 0x0002, 0x0002),
            ("the least normal f32", 0x0080_0000, 0, 0),
            ("the largest denormal f32", 0x007F_FFFF, 0, 0),
            ("the least f32", 1, 0, 0),
            ("1 + 2^-11, a tie down", 0x3F80_1000, 0x3C00, 0x3C00),
            ("over 1 + 2^-11", 0x3F80_1001, 0x3C01, 0x3C00),
            ("1 + 3 * 2^-11, a tie up", 0x3F80_3000, 0x3C02, 0x3C01),
            ("a carry into the exponent", 0x3FFF_F000, 0x4000, 0x3FFF),
        ];
        for &(what, x, rne, toward) in edges {
            for sign in [0, 1u32] {
                for (rtz, want) in [(false, rne), (true, toward)] {
                    let (x, want) = (x | sign << 31, want | sign << 15);
                    assert_eq!(emulated(x, rtz), want, "emulation, {what}: {x:#010x} rtz={rtz}");
                    assert_eq!(short(x, rtz), want, "short form, {what}: {x:#010x} rtz={rtz}");
                }
            }
        }
    }

    /// Every container in `FLOAT_FORMS_CORPUS` in the four settings, on the CPU: the water's
    /// programs are the same with either switch as without, both switches translate what
    /// neither does, and no program the validator takes becomes one it refuses.
    #[test]
    #[ignore = "reads a private corpus: run with --release"]
    fn a_corpus_in_every_setting() {
        use super::super::{self as emit, validator::Validator};
        use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
        emit::set_host_amd(true);
        emit::set_host_min_wave(64);
        emit::set_host_max_wave(64);
        emit::set_host_inline_rt(false);
        emit::set_view_heap_limit(999_999);
        emit::set_view_title_limit(1_000_000 - 2 - (1 << 17) - (1 << 18));
        let files: Vec<_> = std::fs::read_dir(std::env::var_os("FLOAT_FORMS_CORPUS").unwrap())
            .unwrap()
            .map(|f| f.unwrap().path())
            .collect();
        let next = AtomicUsize::new(0);
        const COUNTS: [&str; 8] = [
            "translated", "the water's", "the water's changed", "changed by f16", "changed by gcn",
            "changed by both", "refused with a switch only", "invalid with a switch only",
        ];
        let counts = [const { AtomicUsize::new(0) }; COUNTS.len()];
        let count = |i: usize| counts[i].fetch_add(1, Relaxed);
        let work = || {
            let mut validator = Validator::load(Validator::default_path().as_deref()).expect("dxil.dll");
            while let Some(f) = files.get(next.fetch_add(1, Relaxed)) {
                let c = std::fs::read(f).unwrap();
                let make = |f16_short, gcn| {
                    FORCED.set(Some(Forms { f16_short, gcn, ..Forms::default() }));
                    let r = emit::translate(&c).map(|s| s.dxil);
                    FORCED.set(None);
                    r
                };
                let plain = make(false, false);
                let others = [make(true, false), make(false, true), make(true, true)];
                let Ok(plain) = plain else {
                    assert!(others.iter().all(|r| r.is_err()), "translated with a switch only: {}", f.display());
                    continue;
                };
                count(0);
                let water = super::super::legacy::water(&c);
                if water {
                    count(1);
                }
                let mut taken = None;
                for (i, made) in others.into_iter().enumerate() {
                    let Ok(mut made) = made else {
                        println!("refused: {}", f.display());
                        count(6);
                        continue;
                    };
                    if made == plain {
                        continue;
                    }
                    count(3 + i);
                    if water {
                        println!("water changed: {}", f.display());
                        count(2);
                    }
                    if let Err(e) = validator.validate(&mut made)
                        && *taken.get_or_insert_with(|| validator.validate(&mut plain.clone()).is_ok())
                    {
                        println!("invalid: {} {e}", f.display());
                        count(7);
                    }
                }
            }
        };
        std::thread::scope(|s| {
            for _ in 0..10 {
                std::thread::Builder::new().stack_size(64 << 20).spawn_scoped(s, work).unwrap();
            }
        });
        let counts = counts.map(AtomicUsize::into_inner);
        for (what, n) in COUNTS.iter().zip(counts) {
            println!("{n:6} {what}");
        }
        assert!(counts[0] > 0);
        assert_eq!([counts[2], counts[6], counts[7]], [0; 3]);
    }

    /// `cargo test --release -p larp-shader every_f32 -- --ignored`
    #[test]
    #[ignore = "2^32 inputs in both roundings: run with --release"]
    fn every_f32_narrows_the_same() {
        let n = std::thread::available_parallelism().map_or(4, |n| n.get()) as u64;
        let differ: u64 = std::thread::scope(|s| {
            let part = |t: u64| {
                let mut differ = 0u64;
                for x in (t << 32) / n..((t + 1) << 32) / n {
                    for rtz in [false, true] {
                        differ += u64::from(short(x as u32, rtz) != emulated(x as u32, rtz));
                    }
                }
                differ
            };
            let threads: Vec<_> = (0..n).map(|t| s.spawn(move || part(t))).collect();
            threads.into_iter().map(|t| t.join().unwrap()).sum()
        });
        println!("2^32 f32, two roundings: {differ} differ");
        assert_eq!(differ, 0);
    }
}
// acontese-float-forms:end
