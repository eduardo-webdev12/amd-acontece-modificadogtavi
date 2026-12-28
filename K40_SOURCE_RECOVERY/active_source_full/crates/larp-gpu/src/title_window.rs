//! Which window of the process the picture is shown in.
//!
//! The swap chain is made for a window the title made. A mod loaded in the
//! process can have one of its own (a menu drawn over the picture: topmost,
//! layered, clicked through), and that one is then the first of the process'
//! windows from the top. Taken for the title's, it got the swap chain and the
//! switch to borderless, while the title's own window stayed white in its
//! frame. So the title's windows are told by who made them, and a window that
//! only lies over others is never picked.

use std::sync::OnceLock;

use windows::Win32::Foundation::{HWND, LPARAM};
use windows::Win32::System::Threading::GetCurrentProcessId;
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GWL_EXSTYLE, GetWindowLongPtrW, GetWindowThreadProcessId, IsWindowVisible, WS_EX_LAYERED,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT,
};

/// Whether a window (its handle as a number) is one the title made.
static IS_TITLES: OnceLock<fn(usize) -> bool> = OnceLock::new();

/// Sets what tells a window the title made from any other of the process.
/// Until it is set, every window is one of unknown origin.
pub fn on_title_window(is_titles: fn(usize) -> bool) {
    let _ = IS_TITLES.set(is_titles);
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind {
    /// The title made it.
    Title,
    /// Unknown origin, but a window like any other.
    Other,
    /// Made to lie over others: layered, clicked through, never active or a
    /// tool's.
    Overlay,
}

fn kind(is_titles: bool, ex_style: u32) -> Kind {
    let over = WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW;
    if is_titles {
        Kind::Title
    } else if ex_style & over.0 != 0 {
        Kind::Overlay
    } else {
        Kind::Other
    }
}

/// Of `windows`, from the top down: the title's first one, else the first of
/// unknown origin that is not an overlay.
fn pick(windows: &[(usize, Kind)]) -> Option<usize> {
    let first = |kind| windows.iter().find(|w| w.1 == kind).map(|w| w.0);
    first(Kind::Title).or_else(|| first(Kind::Other))
}

/// A visible top-level window of this process: the one the title made, if
/// it made one.
pub(crate) fn title_window() -> Option<HWND> {
    extern "system" fn visit(hwnd: HWND, found: LPARAM) -> windows::core::BOOL {
        let mut process = 0;
        // SAFETY: a window handle from the enumeration; `found` is ours.
        unsafe {
            GetWindowThreadProcessId(hwnd, Some(&mut process));
            if process == GetCurrentProcessId() && IsWindowVisible(hwnd).as_bool() {
                let at = hwnd.0 as usize;
                let is_titles = IS_TITLES.get().is_some_and(|is_titles| is_titles(at));
                let kind = kind(is_titles, GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32);
                (*(found.0 as *mut Vec<(usize, Kind)>)).push((at, kind));
            }
        }
        true.into()
    }
    let mut found: Vec<(usize, Kind)> = Vec::new();
    // SAFETY: the callback only writes `found`, which outlives the call.
    let _ = unsafe { EnumWindows(Some(visit), LPARAM(&raw mut found as isize)) };
    let picked = pick(&found);
    if found.first().map(|w| w.0) != picked {
        tracing::info!(
            windows = ?found.iter().map(|w| w.1).collect::<Vec<_>>(),
            "swap chain: the process' topmost window is not the title's (a mod's overlay?); it is passed over"
        );
    }
    picked.map(|at| HWND(at as *mut _))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_overlay_on_top_is_never_picked() {
        use Kind::{Other, Overlay, Title};
        for (windows, picked) in [
            (&[(1, Overlay), (2, Title)][..], Some(2)),
            (&[(1, Overlay), (2, Other)], Some(2)),
            // The title's, even under a plain window of someone else's.
            (&[(1, Other), (2, Title), (3, Title)], Some(2)),
            (&[(1, Other), (2, Other)], Some(1)),
            // Only an overlay: the layer makes a window of its own.
            (&[(1, Overlay)], None),
            (&[], None),
        ] {
            assert_eq!(pick(windows), picked, "{windows:?}");
        }
    }

    #[test]
    fn what_a_window_is_told_by() {
        assert_eq!(kind(false, 0), Kind::Other);
        assert_eq!(kind(true, WS_EX_LAYERED.0), Kind::Title);
        for style in [WS_EX_LAYERED, WS_EX_TRANSPARENT, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW] {
            assert_eq!(kind(false, style.0), Kind::Overlay, "{style:?}");
        }
    }

    /// Real windows: a plain one with a mod's kind of overlay above it.
    #[cfg(windows)]
    #[test]
    fn the_plain_window_is_picked_under_a_topmost_overlay() {
        use windows::Win32::UI::WindowsAndMessaging::{
            CreateWindowExW, DestroyWindow, WINDOW_EX_STYLE, WS_EX_TOPMOST, WS_POPUP, WS_VISIBLE,
        };
        let make = |ex_style: WINDOW_EX_STYLE| {
            // SAFETY: a predefined class and NUL-terminated names; no parent,
            // menu or creation data.
            unsafe {
                CreateWindowExW(
                    ex_style,
                    windows::core::w!("STATIC"),
                    windows::core::w!("larp title window test"),
                    WS_POPUP | WS_VISIBLE,
                    0,
                    0,
                    32,
                    32,
                    None,
                    None,
                    None,
                    None,
                )
            }
            .expect("a top-level window")
        };
        let plain = make(WINDOW_EX_STYLE(0));
        let overlay = make(WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TOPMOST);
        assert_eq!(title_window(), Some(plain));
        // SAFETY: our own windows, on their thread.
        unsafe {
            DestroyWindow(plain).expect("destroyed");
            assert_eq!(title_window(), None);
            DestroyWindow(overlay).expect("destroyed");
        }
    }
}
