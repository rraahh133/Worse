//! Harness's own windows around the agent's actions:
//!
//! - The computer use pill (`machine_overlay.rs`) is left out of screen captures with
//!   `WDA_EXCLUDEFROMCAPTURE`, but the GDI capture used here still draws such a window as a black box over
//!   whatever is under it. While the screen is captured, the pill is moved off screen and put back after.
//! - A click on a window that is not in front only activates it in some apps (a chess board, canvases):
//!   the click is lost. The window under the point is brought to the front first.

/// While alive, the pill sits off screen (moved back on drop).
pub(super) struct Aside {
    #[cfg(windows)]
    moved: Option<(isize, i32, i32)>,
}

/// Moves the pill off screen for one capture (no-op when it is hidden or not there).
#[cfg(windows)]
#[allow(unsafe_code)]
pub(super) fn aside() -> Aside {
    use windows_sys::Win32::Foundation::RECT;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        FindWindowW, GetWindowRect, GetWindowThreadProcessId, IsWindowVisible, SetWindowPos,
        SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER,
    };
    let none = Aside { moved: None };
    let Some(harness) = super::focus::harness_pid() else {
        return none;
    };
    let title: Vec<u16> = crate::machine_overlay::TITLE
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    // SAFETY: window-manager queries on a window found by title, then moving that window of the Harness
    // process; every handle is checked for null first.
    unsafe {
        let window = FindWindowW(std::ptr::null(), title.as_ptr());
        if window.is_null() || IsWindowVisible(window) == 0 {
            return none;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(window, &mut pid);
        let mut rect = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        if pid != harness || GetWindowRect(window, &mut rect) == 0 || rect.left <= OFF {
            return none;
        }
        let flags = SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE;
        if SetWindowPos(window, std::ptr::null_mut(), OFF, OFF, 0, 0, flags) == 0 {
            return none;
        }
        // The compositor shows the move with its next frame; a capture before that still sees the pill.
        std::thread::sleep(std::time::Duration::from_millis(40));
        Aside {
            moved: Some((window as isize, rect.left, rect.top)),
        }
    }
}

#[cfg(not(windows))]
pub(super) fn aside() -> Aside {
    Aside {}
}

/// Off-screen position of the pill while capturing.
#[cfg(windows)]
const OFF: i32 = -32000;

#[cfg(windows)]
impl Drop for Aside {
    #[allow(unsafe_code)]
    fn drop(&mut self) {
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            SetWindowPos, SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER,
        };
        if let Some((window, x, y)) = self.moved {
            let flags = SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE;
            // SAFETY: the handle came from FindWindowW above; a stale handle makes the call fail harmlessly.
            unsafe {
                SetWindowPos(window as _, std::ptr::null_mut(), x, y, 0, 0, flags);
            }
        }
    }
}

/// Brings the top-level window under (x, y) to the front when another one is in front; true when it did.
/// Runs right after the pointer moved there, so this process sent the last input and Windows lets it
/// change the foreground window.
#[cfg(windows)]
#[allow(unsafe_code)]
#[allow(clippy::cast_possible_wrap)]
pub(super) fn bring_forward(x: i32, y: i32) -> bool {
    use windows_sys::Win32::Foundation::POINT;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetAncestor, GetForegroundWindow, GetWindowLongPtrW, SetForegroundWindow, WindowFromPoint,
        GA_ROOT, GWL_EXSTYLE, WS_EX_NOACTIVATE,
    };
    // SAFETY: window-manager queries, then activating the window the pointer is on.
    unsafe {
        let window = WindowFromPoint(POINT { x, y });
        if window.is_null() {
            return false;
        }
        let root = GetAncestor(window, GA_ROOT);
        if root.is_null() || root == GetForegroundWindow() {
            return false;
        }
        // Windows that never take focus (taskbar, tool strips) are clicked as they are.
        if GetWindowLongPtrW(root, GWL_EXSTYLE) & WS_EX_NOACTIVATE as isize != 0 {
            return false;
        }
        SetForegroundWindow(root) != 0
    }
}

#[cfg(not(windows))]
pub(super) fn bring_forward(_x: i32, _y: i32) -> bool {
    false
}
