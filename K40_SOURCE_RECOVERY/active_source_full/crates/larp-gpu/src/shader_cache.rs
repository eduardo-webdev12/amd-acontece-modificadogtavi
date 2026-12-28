//! Translated shaders kept on disk (decision 0003): under the configured
//! cache folder, keyed by the container's content, by the translator
//! that translated it (the BLAKE3 of its sources and settings, [`build`]),
//! and by the rules by hash that apply to the container's program
//! (`larp_shader::emit::rules_for`), so a changed translator never serves
//! an old translation, one that did not change keeps its translations
//! through a rebuild, and a rule by hash edited, added or removed translates
//! again only the programs it applies to. Entries go through
//! `larp-pipeline`'s content-addressed cache, which writes them
//! atomically; an entry that does not read back is translated again.
//!
//! The entry is our own encoding of [`HostShader`]: a field added to it
//! must be added to `encode` and `decode` too (entries of older builds
//! are ignored anyway).

use std::path::PathBuf;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use larp_pipeline::{Cache, Converter};
use larp_shader::emit::{HostShader, StaticSampler, UserData};
use larp_shader::resource::RootIndexedView;
use larp_shader::{HwStage, RootType};

static CACHE: OnceLock<Cache> = OnceLock::new();
static HITS: AtomicU64 = AtomicU64::new(0);
static MISSES: AtomicU64 = AtomicU64::new(0);

/// Keeps translated shaders in `dir` from now on.
pub fn use_shader_cache(dir: PathBuf) {
    match Cache::open(crate::pipeline::posicao::cache(dir)) {
        Ok(cache) => {
            let _ = CACHE.set(cache);
        }
        Err(e) => tracing::warn!(error = %e, "shader cache: cannot be opened, every shader is translated afresh"),
    }
}

/// Shaders found in the cache and translated since the start.
pub(crate) fn counts() -> (u64, u64) {
    (HITS.load(Ordering::Relaxed), MISSES.load(Ordering::Relaxed))
}

/// What identifies this translator: the BLAKE3 of its sources
/// (`larp_shader::sources`: the rules by hash are not among them, each
/// program's key takes its own, [`cached`]), of this file (the entries' encoding), of
/// the package version, and of the translation settings it runs with (the loop limit, the view heap's null slot and the
/// end of the title's slots there, the clean-up passes, and every
/// `LARP_` switch a translation reads, `larp_shader::SWITCHES`).
fn build() -> &'static [u8; 32] {
    static BUILD: OnceLock<[u8; 32]> = OnceLock::new();
    BUILD.get_or_init(|| {
        let limit = larp_shader::emit::loop_limit();
        if limit != larp_shader::emit::DEFAULT_LOOP_LIMIT {
            tracing::info!(
                limit,
                "LARP_SHADER_LOOP_LIMIT: translated loops stop sooner"
            );
        }
        let mut hash = blake3::Hasher::new();
        for source in larp_shader::sources().iter().copied().chain([include_str!("shader_cache.rs")]) {
            // acontese-rt-empty:begin
            let kept = without_rt_empty(&without_float_forms(source));
            let source = kept.as_str();
            // (a source that is all marked lines: as if it were not there)
            if source.trim().is_empty() {
                continue;
            }
            // acontese-rt-empty:end
            hash.update(&(source.len() as u64).to_le_bytes());
            hash.update(source.as_bytes());
        }
        hash.update(env!("CARGO_PKG_VERSION").as_bytes());
        hash.update(&limit.to_le_bytes());
        // So are the view heap's null slot (it differs by host GPU) and the
        // null slot that ends the title's slots there (it follows from the
        // host's own regions, `descriptor/host.rs`): a translation cached
        // with another clamp must not be served.
        crate::descriptor::host::probe_view_limit();
        hash.update(&larp_shader::emit::view_heap_limit().to_le_bytes());
        hash.update(&larp_shader::emit::view_title_limit().to_le_bytes());
        // And whether the host runs waves of 32 (wave64 programs are made
        // for them then), whether AMD BVH atomic fences are active, and the
        // switches whose default differs under Wine (`LARP_LOOP_EXIT`,
        // `LARP_JOIN_EDGES`): their names in `SWITCHES` below see only what
        // the environment says.
        hash.update(&[
            u8::from(larp_shader::emit::host_uses_wave32()),
            u8::from(larp_shader::emit::bvh_fences_enabled()),
            u8::from(larp_shader::emit::heap_first_lane_enabled()),
            u8::from(larp_shader::emit::coherent_views_enabled()),
            u8::from(larp_shader::emit::loop_exit()),
            u8::from(larp_shader::emit::join_edges()),
        ]);
        // So are the switches a translation reads: without them here a
        // run with a translator switch set is served the translations an
        // earlier run of the same executable cached with the switch unset.
        for name in larp_shader::SWITCHES {
            hash.update(name.as_bytes());
            hash.update(b"=");
            if let Some(value) = std::env::var_os(name) {
                hash.update(value.as_encoded_bytes());
            }
            hash.update(&[0]);
        }
        // And `LARP_NO_LIVE_QUADS` as it comes out on this host, an AMD card's default
        // included (the host device is made by now, as for the fences above): nothing when
        // it takes no program, so the keys of other hosts stay as they were.
        if let Some(value) = larp_shader::emit::no_live_quads_key() {
            hash.update(b"LARP_NO_LIVE_QUADS=");
            hash.update(value.as_bytes());
            hash.update(&[0]);
        }
        // acontese-legacy-form:begin
        // And `LARP_LEGACY_FORM` when it is not 2. Its code is left out of the sources above, so
        // what was kept with 2 stays valid; another form takes the form and that code, marked
        // lines included: no form is served what another made, nor what older code made.
        if let Some(form) = larp_shader::emit::legacy_form_key() {
            hash.update(b"LARP_LEGACY_FORM=");
            hash.update(&[form]);
            // (the rules of the form: the water's programs keep the whole guard)
            hash.update(b"water=2;");
            for source in larp_shader::sources() {
                // (the float forms' code is keyed below, when one is on)
                let source = without_float_forms(source);
                if source.trim().is_empty() {
                    continue;
                }
                hash.update(&(source.len() as u64).to_le_bytes());
                hash.update(source.as_bytes());
            }
        }
        // acontese-legacy-form:end
        // acontese-float-forms:begin
        // And `LARP_F16_SHORT` and `LARP_GCN_FLOAT` when one is on, with all of the sources.
        // With both off nothing: what was kept before there were any stays valid.
        if let Some(forms) = larp_shader::emit::float_forms_key() {
            hash.update(b"LARP_F16_SHORT,LARP_GCN_FLOAT=");
            hash.update(&forms);
            for source in larp_shader::sources() {
                hash.update(&(source.len() as u64).to_le_bytes());
                hash.update(source.as_bytes());
            }
        }
        // acontese-float-forms:end
        // And which clean-up passes ran over the translated code.
        hash.update(&larp_shader::emit::shader_opt().to_le_bytes());
        *hash.finalize().as_bytes()
    })
}

// acontese-rt-empty:begin
/// acontese-amdlegacy: `source` without the lines from each `acontese-rt-empty:begin` mark to
/// its `acontese-rt-empty:end` mark, both included. `LARP_RT_EMPTY` changes only the
/// programs with a node test or a listed walk, and keys only theirs (`larp_shader::emit`
/// `by_hash::rules_for`): its code left out of the sources the build is keyed on, every other
/// translation kept on disk by the build without it stays valid.
fn without_rt_empty(source: &str) -> String {
    let mut kept = String::with_capacity(source.len());
    let mut inside = false;
    for line in source.split_inclusive('\n') {
        let mark = line.trim();
        if matches!(mark, "// acontese-rt-empty:begin" | "// acontese-legacy-form:begin") {
            inside = true;
        } else if matches!(mark, "// acontese-rt-empty:end" | "// acontese-legacy-form:end") {
            inside = false;
        } else if !inside {
            kept.push_str(line);
        }
    }
    kept
}

/// `source` without the lines from each `acontese-float-forms:begin` mark to its end mark, both
/// included. (Taken out before [`without_rt_empty`]: some are inside its marks.)
fn without_float_forms(source: &str) -> String {
    let mut inside = false;
    source
        .split_inclusive('\n')
        .filter(|line| {
            let mark = line.trim();
            let was = inside;
            inside = mark == "// acontese-float-forms:begin" || inside && mark != "// acontese-float-forms:end";
            !was && !inside
        })
        .collect()
}

#[cfg(test)]
mod float_forms_marks {
    use super::*;

    #[test]
    fn marked_lines_are_left_out() {
        let s = "a\n// acontese-legacy-form:begin\nb\n    // acontese-float-forms:begin\nc\n    \
                 // acontese-float-forms:end\nd\n// acontese-legacy-form:end\ne\n";
        assert_eq!(
            without_float_forms(s),
            "a\n// acontese-legacy-form:begin\nb\nd\n// acontese-legacy-form:end\ne\n"
        );
        assert_eq!(without_rt_empty(&without_float_forms(s)), "a\ne\n");
        assert_eq!(without_float_forms("x\r\ny"), "x\r\ny");
        let floats: Vec<_> = larp_shader::sources().iter().filter(|s| without_float_forms(s).is_empty()).collect();
        assert_eq!(floats.len(), 1, "`emit/floats.rs` alone is all marked lines");
    }

    /// Against a cache another build of the translator made: how many of the containers in
    /// `FLOAT_FORMS_CORPUS` this build finds in `FLOAT_FORMS_CACHE` (the folder of the two-digit
    /// folders, only read), and that it translates each of those to the same bytes. With a
    /// switch on it is to find none; `FLOAT_FORMS_FOUND=0` says so. No device is made.
    #[test]
    #[ignore = "reads a private corpus and a cache; CPU only"]
    fn keys_and_translations_of_a_kept_cache() {
        use larp_shader::emit;
        assert!(crate::host::host_cell().get_or_init(|| None).is_none(), "a host device was made already");
        emit::set_host_amd(true);
        emit::set_host_min_wave(64);
        emit::set_host_max_wave(64);
        emit::set_host_inline_rt(false);
        emit::set_view_heap_limit(999_999);
        emit::set_view_title_limit(1_000_000 - 2 - (1 << 17) - (1 << 18));
        let dir = |name| PathBuf::from(std::env::var_os(name).expect(name));
        let cache = dir("FLOAT_FORMS_CACHE");
        let files: Vec<PathBuf> =
            std::fs::read_dir(dir("FLOAT_FORMS_CORPUS")).unwrap().map(|f| f.unwrap().path()).collect();
        let next = AtomicU64::new(0);
        let (found, same, containers) = (AtomicU64::new(0), AtomicU64::new(0), AtomicU64::new(0));
        let build = build();
        println!("build {}", blake3::Hash::from(*build).to_hex());
        let work = || {
            while let Some(f) = files.get(next.fetch_add(1, Ordering::Relaxed) as usize) {
                let c = std::fs::read(f).unwrap();
                if !c.starts_with(b"DXBC") {
                    continue;
                }
                containers.fetch_add(1, Ordering::Relaxed);
                let rules = emit::rules_for(&c);
                let marks = [u8::from(emit::host_uses_wave32()), u8::from(emit::differs_by_diagnostics(&c))];
                let input = [&build[..], &marks, &rules, &c].concat();
                type Make = fn(&[u8]) -> Result<HostShader, larp_shader::ShaderError>;
                let kinds: [(&'static str, Make); 3] = [
                    ("shader.dxil", emit::translate),
                    ("shader-quad-mask.dxil", emit::translate_quad_masked),
                    ("shader-mesh-compute.dxil", emit::translate_mesh_as_compute),
                ];
                for (id, make) in kinds {
                    let make = |c: &[u8]| make(c).map_err(|e| e.to_string());
                    let converter = Translate { id, translate: make, ran: AtomicBool::new(false) };
                    let hex = larp_pipeline::CacheKey::new(&converter, &input).to_hex();
                    let Ok(kept) = std::fs::read(cache.join(&hex[..2]).join(&hex[2..])) else { continue };
                    found.fetch_add(1, Ordering::Relaxed);
                    if make(&c).is_ok_and(|s| encode(&s) == kept) {
                        same.fetch_add(1, Ordering::Relaxed);
                    } else {
                        println!("differs: {id} {}", f.display());
                    }
                }
            }
        };
        std::thread::scope(|s| {
            for _ in 0..10 {
                std::thread::Builder::new().stack_size(64 << 20).spawn_scoped(s, work).unwrap();
            }
        });
        let [found, same, containers] = [found, same, containers].map(AtomicU64::into_inner);
        println!("{containers} containers: {found} kept entries found by key, {same} of them the same bytes");
        assert_eq!(found, same);
        let none = std::env::var("FLOAT_FORMS_FOUND").is_ok_and(|v| v == "0");
        assert_eq!(found == 0, none);
    }
}

#[cfg(test)]
mod rt_empty_marks {
    #[test]
    fn marked_lines_are_left_out() {
        let s = "a\r\n    // acontese-rt-empty:begin\r\nb\r\n    // acontese-rt-empty:end\r\nc\r\n";
        assert_eq!(super::without_rt_empty(s), "a\r\nc\r\n");
        assert_eq!(super::without_rt_empty("x\ny"), "x\ny");
        let s = "a\n// acontese-legacy-form:begin\nb\n// acontese-legacy-form:end\nc\n";
        assert_eq!(super::without_rt_empty(s), "a\nc\n");
    }
}
// acontese-rt-empty:end
/// The translation of a console shader container, from the cache when
/// there is one.
pub(crate) fn host_shader(container: &[u8]) -> Result<HostShader, String> {
    let translate = |c: &[u8]| larp_shader::emit::translate(c).map_err(|e| e.to_string());
    translation(container, "shader.dxil", translate)
}

/// The quad mask variant of a pixel program's translation
/// (`larp_shader::emit::translate_quad_masked`), from the cache when there
/// is one: an entry of its own, beside the program's translation.
pub(crate) fn host_shader_quad_masked(container: &[u8]) -> Result<HostShader, String> {
    let translate = |c: &[u8]| larp_shader::emit::translate_quad_masked(c).map_err(|e| e.to_string());
    translation(container, "shader-quad-mask.dxil", translate)
}

/// A mesh program as a compute program for a host without mesh shaders
/// (`larp_shader::emit::translate_mesh_as_compute`), from the cache when there is one.
pub(crate) fn host_shader_mesh_compute(container: &[u8]) -> Result<HostShader, String> {
    let translate = |c: &[u8]| larp_shader::emit::translate_mesh_as_compute(c).map_err(|e| e.to_string());
    translation(container, "shader-mesh-compute.dxil", translate)
}

fn translation(
    container: &[u8],
    id: &'static str,
    translate: impl Fn(&[u8]) -> Result<HostShader, String> + Send + Sync,
) -> Result<HostShader, String> {
    match CACHE.get() {
        Some(cache) => cached(
            cache,
            id,
            build(),
            larp_shader::emit::host_uses_wave32(),
            larp_shader::emit::differs_by_diagnostics(container),
            &larp_shader::emit::rules_for(container),
            container,
            translate,
        ),
        None => translate(container),
    }
}

/// The cache entry's converter: the build, host wave mode, diagnostics mark,
/// rules and container in ([`KEYED`] bytes before the container), the encoded
/// translation out. `ran` tells a miss from a hit.
struct Translate<F> {
    /// The converter's name: the translation or its quad mask variant.
    id: &'static str,
    translate: F,
    ran: AtomicBool,
}

impl<F: Fn(&[u8]) -> Result<HostShader, String> + Send + Sync> Converter for Translate<F> {
    fn id(&self) -> &'static str {
        self.id
    }
    fn version(&self) -> u32 {
        // Version 1 did not distinguish translations made for 32-lane hosts.
        2
    }
    fn convert(&self, input: &[u8]) -> anyhow::Result<Vec<u8>> {
        self.ran.store(true, Ordering::Relaxed);
        let shader = (self.translate)(&input[KEYED..]).map_err(anyhow::Error::msg)?;
        let _zone = larp_tracy::zone!("shader cache: encode");
        Ok(encode(&shader))
    }
}

/// The key's bytes before the container: the build, the host wave mode, the
/// diagnostics mark and the rules.
const KEYED: usize = 32 + 1 + 1 + 32;

/// `diagnostics`: whether this build's translation of the container is one a
/// build without the diagnostics feature does not make
/// (`larp_shader::emit::differs_by_diagnostics`). Only those entries are
/// kept apart: every other translation is the same in both builds, which
/// share them. `rules`: the digest of the rules by hash that apply to the
/// container's program (`larp_shader::emit::rules_for`).
fn cached(
    cache: &Cache,
    id: &'static str,
    build: &[u8; 32],
    wave32: bool,
    diagnostics: bool,
    rules: &[u8; 32],
    container: &[u8],
    translate: impl Fn(&[u8]) -> Result<HostShader, String> + Send + Sync,
) -> Result<HostShader, String> {
    let input = [&build[..], &[u8::from(wave32)], &[u8::from(diagnostics)], &rules[..], container].concat();
    debug_assert_eq!(input.len(), KEYED + container.len());
    let converter = Translate {
        id,
        translate,
        ran: AtomicBool::new(false),
    };
    for _ in 0..2 {
        let path = cache
            .get_or_convert(&converter, &input)
            .map_err(|e| format!("{e:#}"))?;
        let read = {
            let _zone = larp_tracy::zone!("shader cache: read");
            std::fs::read(&path).ok().and_then(|b| decode(&b))
        };
        if let Some(shader) = read {
            let (counter, what) = if converter.ran.load(Ordering::Relaxed) {
                (&MISSES, "translated and cached")
            } else {
                (&HITS, "from the cache")
            };
            counter.fetch_add(1, Ordering::Relaxed);
            tracing::trace!(path = %path.display(), "shader cache: {what}");
            return Ok(shader);
        }
        tracing::debug!(path = %path.display(), "shader cache: entry unreadable, translated again");
        let _ = std::fs::remove_file(&path);
    }
    MISSES.fetch_add(1, Ordering::Relaxed);
    (converter.translate)(container)
}

const MAGIC: &[u8; 4] = b"VSH1";
const STAGES: [HwStage; 8] = [
    HwStage::Ls,
    HwStage::Hs,
    HwStage::Es,
    HwStage::Gs,
    HwStage::Vs,
    HwStage::Ps,
    HwStage::Ms,
    HwStage::Cs,
];

fn root_code(r: RootType) -> u32 {
    match r {
        RootType::Constants => 0,
        RootType::Descriptor => 1,
        RootType::Table => 2,
        RootType::ImmediateSampler => 3,
        RootType::ResourceHeap => 4,
        RootType::SamplerHeap => 5,
        RootType::Other(x) => 6 + x,
    }
}

fn root_type(code: u32) -> RootType {
    match code {
        0 => RootType::Constants,
        1 => RootType::Descriptor,
        2 => RootType::Table,
        3 => RootType::ImmediateSampler,
        4 => RootType::ResourceHeap,
        5 => RootType::SamplerHeap,
        x => RootType::Other(x - 6),
    }
}

/// Little-endian words and length-prefixed lists.
fn encode(s: &HostShader) -> Vec<u8> {
    let mut out = MAGIC.to_vec();
    let word = |out: &mut Vec<u8>, v: u32| out.extend(v.to_le_bytes());
    let stage = STAGES.iter().position(|&x| x == s.stage).unwrap_or(0) as u32;
    word(&mut out, stage);
    word(&mut out, s.dxil.len() as u32);
    out.extend(&s.dxil);
    word(&mut out, s.user_data.len() as u32);
    for u in &s.user_data {
        for v in [u.index, u32::from(u.slot), root_code(u.root), u.dword] {
            word(&mut out, v);
        }
    }
    word(&mut out, s.samplers.len() as u32);
    for sampler in &s.samplers {
        for &v in sampler {
            word(&mut out, v);
        }
    }
    word(&mut out, s.static_samplers.len() as u32);
    for t in &s.static_samplers {
        let [u, v, w] = t.address;
        let words = [
            t.filter,
            u,
            v,
            w,
            t.mip_lod_bias.to_bits(),
            t.max_anisotropy,
            t.comparison,
            t.border,
            t.min_lod.to_bits(),
            t.max_lod.to_bits(),
        ];
        for v in words {
            word(&mut out, v);
        }
    }
    for slots in [&s.root_cbvs, &s.root_srvs, &s.root_uavs] {
        word(&mut out, slots.len() as u32);
        out.extend(slots);
    }
    word(&mut out, s.root_indexed_views.len() as u32);
    for view in &s.root_indexed_views {
        for value in [
            u32::from(view.table_slot),
            u32::from(view.constant_slot),
            view.constant_dword,
            view.byte_offset,
            u32::from(view.shift),
        ] {
            word(&mut out, value);
        }
    }
    word(&mut out, s.half_views.len() as u32);
    for &(slot, dword) in &s.half_views {
        word(&mut out, u32::from(slot));
        word(&mut out, dword);
    }
    word(&mut out, s.half_accesses);
    for n in s.lds_meetings {
        word(&mut out, n);
    }
    word(&mut out, s.constant_reads.len() as u32);
    for &(slot, dword, end, computed) in &s.constant_reads {
        for value in [u32::from(slot), dword, end, computed] {
            word(&mut out, value);
        }
    }
    word(&mut out, s.slot_views.len() as u32);
    for &(slot, entry) in &s.slot_views {
        word(&mut out, u32::from(slot));
        word(&mut out, entry);
    }
    out
}

fn decode(bytes: &[u8]) -> Option<HostShader> {
    struct Reader<'a>(&'a [u8]);
    impl<'a> Reader<'a> {
        fn take(&mut self, n: usize) -> Option<&'a [u8]> {
            let (head, rest) = self.0.split_at_checked(n)?;
            self.0 = rest;
            Some(head)
        }
        fn word(&mut self) -> Option<u32> {
            Some(u32::from_le_bytes(self.take(4)?.try_into().ok()?))
        }
        fn list(&mut self) -> Option<Vec<u8>> {
            let n = self.word()? as usize;
            Some(self.take(n)?.to_vec())
        }
    }
    let mut r = Reader(bytes);
    if r.take(4)? != MAGIC {
        return None;
    }
    let stage = *STAGES.get(r.word()? as usize)?;
    let dxil = r.list()?;
    let n = r.word()? as usize;
    let mut user_data = Vec::with_capacity(n.min(256));
    for _ in 0..n {
        user_data.push(UserData {
            index: r.word()?,
            slot: u8::try_from(r.word()?).ok()?,
            root: root_type(r.word()?),
            dword: r.word()?,
        });
    }
    let n = r.word()? as usize;
    let mut samplers = Vec::with_capacity(n.min(256));
    for _ in 0..n {
        samplers.push([r.word()?, r.word()?, r.word()?, r.word()?]);
    }
    let n = r.word()? as usize;
    let mut static_samplers = Vec::with_capacity(n.min(256));
    for _ in 0..n {
        static_samplers.push(StaticSampler {
            filter: r.word()?,
            address: [r.word()?, r.word()?, r.word()?],
            mip_lod_bias: f32::from_bits(r.word()?),
            max_anisotropy: r.word()?,
            comparison: r.word()?,
            border: r.word()?,
            min_lod: f32::from_bits(r.word()?),
            max_lod: f32::from_bits(r.word()?),
        });
    }
    let root_cbvs = r.list()?;
    let root_srvs = r.list()?;
    let root_uavs = r.list()?;
    let n = r.word()? as usize;
    let mut root_indexed_views = Vec::with_capacity(n.min(256));
    for _ in 0..n {
        root_indexed_views.push(RootIndexedView {
            table_slot: u8::try_from(r.word()?).ok()?,
            constant_slot: u8::try_from(r.word()?).ok()?,
            constant_dword: r.word()?,
            byte_offset: r.word()?,
            shift: u8::try_from(r.word()?).ok().filter(|&s| s < 32)?,
        });
    }
    let n = r.word()? as usize;
    let mut half_views = Vec::with_capacity(n.min(256));
    for _ in 0..n {
        half_views.push((u8::try_from(r.word()?).ok()?, r.word()?));
    }
    let half_accesses = r.word()?;
    let lds_meetings = [r.word()?, r.word()?];
    let n = r.word()? as usize;
    let mut constant_reads = Vec::with_capacity(n.min(256));
    for _ in 0..n {
        constant_reads.push((u8::try_from(r.word()?).ok()?, r.word()?, r.word()?, r.word()?));
    }
    let n = r.word()? as usize;
    let mut slot_views = Vec::with_capacity(n.min(256));
    for _ in 0..n {
        slot_views.push((u8::try_from(r.word()?).ok()?, r.word()?));
    }
    r.0.is_empty().then_some(HostShader {
        stage,
        dxil,
        user_data,
        samplers,
        static_samplers,
        root_cbvs,
        root_srvs,
        root_uavs,
        root_indexed_views,
        half_views,
        half_accesses,
        lds_meetings,
        constant_reads,
        slot_views,
    })
}

#[cfg(test)]
#[path = "../../larp-shader/tests/page_boundaries/dispatch.rs"]
mod page_boundary;

#[cfg(test)]
#[test]
#[ignore = "requires D3D12 with shader model 6.6"]
fn page_boundary_shader_cache_replays_dispatch() {
    use larp_shader::emit::{self, host::Host};

    let host = Host::new().expect("D3D12 host");
    let unique = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("larp-shader-boundary-{}-{unique}", std::process::id()));
    let cache = Cache::open(&dir).expect("create empty shader cache");
    let lookup = |cache: &Cache, container: &[u8], translate: fn(&[u8]) -> Result<HostShader, String>| {
        let build = build();
        cached(
            cache,
            "shader.dxil",
            build,
            emit::host_uses_wave32(),
            emit::differs_by_diagnostics(container),
            &emit::rules_for(container),
            container,
            translate,
        )
        .expect("load shader translation")
    };

    let before = counts();
    page_boundary::resident_boundary_load(&host, |container| {
        lookup(&cache, container, |bytes| emit::translate(bytes).map_err(|e| e.to_string()))
    });
    assert_eq!(counts(), (before.0, before.1 + 1), "cold dispatch must translate");

    let cache = Cache::open(&dir).expect("reopen populated shader cache");
    page_boundary::resident_boundary_load(&host, |container| {
        lookup(&cache, container, |_| panic!("disk cache did not serve the translation"))
    });
    assert_eq!(counts(), (before.0 + 1, before.1 + 1), "warm dispatch must load from disk");
    std::fs::remove_dir_all(dir).expect("remove test shader cache");
}
