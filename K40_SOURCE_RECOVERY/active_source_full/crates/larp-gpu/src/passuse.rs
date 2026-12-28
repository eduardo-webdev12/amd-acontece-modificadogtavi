//! acontese-amdlegacy (diagnostic): `LARP_PASS_USE=<file>` writes what each draw, dispatch, copy
//! and clear of a few frames in 600 reads and writes, by the title's resources, and the order the
//! lists went to the queues. What passes depend on one another, and so which can run beside each
//! other, is read off it (no build feature: it runs in the build that is measured).
//!
//! A line is `P <list> <n> <kind> <name> | <use> ...`; a use is `r`/`w` and the texture
//! (`t<address of its object>:<w>x<h>x<d>f<format>`) or the buffer's bytes (`b<address>+<bytes>`),
//! `c` a constant buffer, `H` the program picks views from the heap by an index of its own,
//! `M` it reads title memory by address. `S <queue> <submission> <list> ...` is a submission.

use std::io::Write;
use std::sync::{Mutex, OnceLock};

use crate::descriptor::View;
use crate::object::This;

type Out = Mutex<std::io::BufWriter<std::fs::File>>;

fn file() -> Option<&'static Out> {
    static FILE: OnceLock<Option<Out>> = OnceLock::new();
    FILE.get_or_init(|| {
        let path = std::env::var("LARP_PASS_USE").ok()?;
        std::fs::File::create(path).ok().map(|f| Mutex::new(std::io::BufWriter::new(f)))
    })
    .as_ref()
}

/// Whether this moment's commands are written.
pub(crate) fn on() -> bool {
    file().is_some() && {
        let at = crate::queue::presented();
        at > 600 && at % 600 < 6
    }
}

fn say(line: std::fmt::Arguments<'_>) {
    if let Some(f) = file() {
        let mut f = f.lock().unwrap_or_else(|e| e.into_inner());
        let _ = f.write_fmt(line);
        let _ = f.write_all(b"\n");
    }
}

pub(crate) fn texture(what: char, resource: This) -> String {
    if resource.is_null() {
        return String::new();
    }
    if let Some((at, len)) = crate::resource::buffer_bytes(resource) {
        return format!(" {what}b{:x}+{len:x}", at as usize);
    }
    format!(" {what}t{:x}:{}", resource as usize, crate::resource::size_text(resource))
}

pub(crate) fn view(v: &View, out: &mut String) {
    use std::fmt::Write as _;
    if let Some((address, len)) = crate::descriptor::host::buffer_range(v) {
        let what = match v {
            View::Constant(..) => 'c',
            View::Unordered(..) | View::Placed(true, ..) => 'w',
            _ => 'r',
        };
        let _ = write!(out, " {what}b{address:x}+{len:x}");
        return;
    }
    let placed = crate::descriptor::host::placed_texture(v);
    match placed.as_ref().unwrap_or(v) {
        View::Shader(r, _) => out.push_str(&texture('r', *r as This)),
        View::Unordered(r, _, _) => out.push_str(&texture('w', *r as This)),
        View::Placed(w, resource, desc) => {
            let address = u64::from(desc[10]) | u64::from(desc[11]) << 32;
            let _ = write!(out, " {}p{address:x}:{}x{}f{}", if *w { 'w' } else { 'r' }, resource[4], resource[6], resource[8]);
        }
        _ => {}
    }
}

pub(crate) fn note(list: u64, kind: &str, name: &str, uses: &str) {
    static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    say(format_args!("P {list} {n} {kind} {name} |{uses}"));
}

/// Lists `ids` went to `queue` as submission `submission`.
pub(crate) fn submitted(queue: usize, submission: u64, ids: impl Iterator<Item = u64>) {
    if on() {
        let ids: Vec<String> = ids.map(|i| i.to_string()).collect();
        say(format_args!("S {queue} {submission} {} {}", crate::queue::presented(), ids.join(" ")));
        if let Some(f) = file() {
            let _ = f.lock().unwrap_or_else(|e| e.into_inner()).flush();
        }
    }
}
