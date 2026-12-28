//! acontese-amdlegacy (22/12/2026), for comparisons only: settings read again while the game
//! runs (`LARP_AMBIENT_LIVE=<file>`, unset: nothing of this runs), so two of them can be seen
//! from one place and at one moment. Lines `name=value`, `#` for notes:
//! - the bounds of the missed rays' sky (`crate::ambient`): `reflect`, `specular`, `alpha`, ...
//! - `lod=<scale>`: `LARP_LOD_SCALE`.
//! - `tc.<name>=<value>`: a time cycle value, over `LARP_TIMECYCLE_OVERRIDES`; a line taken away
//!   gives it back (the title writes them every frame).
//! - `phase=<rules>`: `LARP_PHASE_RATE`.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Instant, SystemTime};

pub type Lines = Arc<Vec<(String, String)>>;

fn file() -> Option<&'static PathBuf> {
    static FILE: OnceLock<Option<PathBuf>> = OnceLock::new();
    FILE.get_or_init(|| std::env::var_os("LARP_AMBIENT_LIVE").filter(|v| !v.is_empty()).map(Into::into)).as_ref()
}

/// Whether a file was named.
pub fn on() -> bool {
    file().is_some()
}

pub(crate) fn lines(text: &str) -> Vec<(String, String)> {
    text.lines()
        .filter(|l| !l.trim_start().starts_with('#'))
        .filter_map(|l| l.split_once('='))
        .map(|(name, value)| (name.trim().to_owned(), value.trim().to_owned()))
        .collect()
}

struct State {
    looked: Option<Instant>,
    changed: Option<SystemTime>,
    turn: u64,
    lines: Lines,
}

/// The file's lines and how many times they were taken (from 1), looked at four times a second;
/// `None` without a file named or before it was read.
pub fn now() -> Option<(u64, Lines)> {
    let file = file()?;
    static STATE: OnceLock<Mutex<State>> = OnceLock::new();
    let state = STATE.get_or_init(|| Mutex::new(State { looked: None, changed: None, turn: 0, lines: Lines::default() }));
    let mut s = state.lock().unwrap_or_else(|e| e.into_inner());
    if s.looked.is_none_or(|t| t.elapsed().as_millis() >= 250) {
        s.looked = Some(Instant::now());
        let changed = std::fs::metadata(file).and_then(|m| m.modified()).ok();
        if changed.is_some()
            && changed != s.changed
            && let Ok(text) = std::fs::read_to_string(file)
        {
            s.changed = changed;
            s.turn += 1;
            s.lines = Arc::new(lines(&text));
            tracing::info!(turn = s.turn, lines = ?s.lines, "LARP_AMBIENT_LIVE read");
        }
    }
    (s.turn > 0).then(|| (s.turn, s.lines.clone()))
}

/// The last value of `name`.
pub fn value(name: &str) -> Option<String> {
    now()?.1.iter().rev().find(|(n, _)| n == name).map(|(_, v)| v.clone())
}

#[cfg(test)]
mod tests {
    #[test]
    fn takes_names_and_values() {
        let got = super::lines("# a=b\r\n lod = 0.35\r\nphase=24:0;25:0\nnothing\n");
        assert_eq!(got, [("lod".to_owned(), "0.35".to_owned()), ("phase".to_owned(), "24:0;25:0".to_owned())]);
    }
}
