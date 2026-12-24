//! Win32 side of the overlay pill: no focus, no taskbar button, out of screen captures, top centre.

pub(super) use imp::{activatable, fit, prepare, set_visible};

#[cfg(windows)]
#[allow(unsafe_code)]
mod imp {
    use slint::winit_030::winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use slint::winit_030::WinitWindowAccessor;
    use windows_sys::Win32::Foundation::{HWND, POINT, RECT};
    use windows_sys::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTOPRIMARY,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetCursorPos, GetWindowLongPtrW, GetWindowRect, IsWindowVisible, IsZoomed,
        SetForegroundWindow, SetWindowDisplayAffinity, SetWindowLongPtrW, SetWindowPos, ShowWindow,
        GWL_EXSTYLE, HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SW_HIDE,
        SW_SHOW, SW_SHOWNOACTIVATE, WDA_EXCLUDEFROMCAPTURE, WS_EX_APPWINDOW, WS_EX_NOACTIVATE,
        WS_EX_TOOLWINDOW,
    };

    /// Gap between the top of the work area and the pill, in physical pixels.
    const TOP: i32 = 8;

    fn hwnd(window: &slint::Window) -> Option<HWND> {
        window
            .with_winit_window(|w| match w.window_handle().ok()?.as_raw() {
                RawWindowHandle::Win32(raw) => Some(raw.hwnd.get() as HWND),
                _ => None,
            })
            .flatten()
    }

    fn rect(hwnd: HWND) -> Option<RECT> {
        let mut r = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        // SAFETY: `hwnd` is the live overlay window; `r` is a valid out pointer.
        (unsafe { GetWindowRect(hwnd, &mut r) } != 0).then_some(r)
    }

    /// No focus, no taskbar button, not in screenshots, top centre of the primary work area.
    #[allow(clippy::cast_possible_wrap)]
    pub(in crate::machine_overlay) fn prepare(window: &slint::Window) -> bool {
        let Some(hwnd) = hwnd(window) else {
            return false;
        };
        // SAFETY: plain Win32 calls on our own live window; out pointers are valid locals.
        unsafe {
            let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            let ex =
                (ex | (WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE) as isize) & !(WS_EX_APPWINDOW as isize);
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex);
            let excluded = SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE) != 0;
            let size = pill_window(window.scale_factor());
            clip(hwnd, size);
            resize(hwnd, size);
            place(hwnd) && excluded
        }
    }

    /// Size of the pill window in logical pixels and the pill's inset in it (`ui/machine_overlay.slint`).
    const WINDOW: (f32, f32) = (520.0, 56.0);
    const INSET: f32 = 6.0;

    /// The size the window has to have, in physical pixels.
    #[allow(clippy::cast_possible_truncation)]
    fn pill_window(scale: f32) -> (i32, i32) {
        (
            (WINDOW.0 * scale).round() as i32,
            (WINDOW.1 * scale).round() as i32,
        )
    }

    // 修复：GPU 渲染时透明窗口可能画不出逐像素透明，胶囊外面露出一个黑色方框；用圆角区域把窗口裁成
    // 胶囊形状，方框就不会出现。
    // 修复：以前按窗口的实际大小裁剪，窗口被系统最大化时就裁出一个盖住整个屏幕的巨大胶囊；
    // 现在只按胶囊应有的大小裁剪，窗口再大也只露出（并只接收点击）胶囊那一块。
    fn clip(hwnd: HWND, (w, h): (i32, i32)) {
        use windows_sys::Win32::Graphics::Gdi::{CreateRoundRectRgn, DeleteObject, SetWindowRgn};
        #[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
        let inset = (INSET * h as f32 / WINDOW.1).round() as i32;
        let pill = h - 2 * inset;
        // SAFETY: the region is created here and handed to the system on success (deleted on failure).
        unsafe {
            let region = CreateRoundRectRgn(inset, inset, w - inset + 1, h - inset + 1, pill, pill);
            if !region.is_null() && SetWindowRgn(hwnd, region, 1) == 0 {
                DeleteObject(region);
            }
        }
    }

    /// Gives a visible window its own size back; true when it had another one.
    fn resize(hwnd: HWND, (w, h): (i32, i32)) -> bool {
        // SAFETY: plain Win32 calls on our own live window.
        unsafe {
            let zoomed = IsZoomed(hwnd) != 0;
            let same = rect(hwnd).is_some_and(|r| {
                (r.right - r.left - w).abs() <= 2 && (r.bottom - r.top - h).abs() <= 2
            });
            if IsWindowVisible(hwnd) == 0 || (same && !zoomed) {
                return false;
            }
            if zoomed {
                // Restores without activating.
                ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            }
            let flags = SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE;
            SetWindowPos(hwnd, std::ptr::null_mut(), 0, 0, w, h, flags);
        }
        true
    }

    // 修复：平板模式（ROG Ally 等掌机）会把普通窗口最大化，胶囊窗口也被放大到整个屏幕；每次轮询都检查，
    // 被放大就恢复原来的大小和位置。
    /// Undoes a size the system gave the pill (tablet mode maximizes windows). Called on every poll.
    pub(in crate::machine_overlay) fn fit(window: &slint::Window) {
        if let Some(hwnd) = hwnd(window) {
            let size = pill_window(window.scale_factor());
            if resize(hwnd, size) {
                clip(hwnd, size);
                place(hwnd);
            }
        }
    }

    /// Moves the pill to the top centre of the primary work area.
    fn place(hwnd: HWND) -> bool {
        // SAFETY: plain Win32 calls on our own live window; out pointers are valid locals.
        unsafe {
            let monitor = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
            let mut info: MONITORINFO = std::mem::zeroed();
            info.cbSize = u32::try_from(std::mem::size_of::<MONITORINFO>()).unwrap_or(0);
            if GetMonitorInfoW(monitor, &mut info) == 0 {
                return false;
            }
            let Some(own) = rect(hwnd) else {
                return false;
            };
            let work = info.rcWork;
            let width = own.right - own.left;
            let x = work.left + (work.right - work.left - width) / 2;
            SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                x,
                work.top + TOP,
                0,
                0,
                SWP_NOSIZE | SWP_NOACTIVATE,
            ) != 0
        }
    }

    /// Off screen longer than this means the helper that moved it aside for a capture never put it back.
    const STRANDED: std::time::Duration = std::time::Duration::from_secs(3);

    thread_local! {
        static OFF_SINCE: std::cell::Cell<Option<std::time::Instant>> = const { std::cell::Cell::new(None) };
    }

    // 修复：helper 截图时把胶囊移到屏幕外（computer_mcp/overlay.rs），若回合被取消、helper 在截图中途被杀，
    // 胶囊就永远停在 -32000 处，看起来“消失”了；离屏超过 3 秒就放回顶部中间。
    fn rescue(hwnd: HWND) {
        let off = rect(hwnd).is_some_and(|r| r.left <= -10_000);
        let since = OFF_SINCE.get();
        match (off, since) {
            (false, _) => OFF_SINCE.set(None),
            (true, None) => OFF_SINCE.set(Some(std::time::Instant::now())),
            (true, Some(t)) if t.elapsed() > STRANDED => {
                OFF_SINCE.set(None);
                place(hwnd);
            }
            _ => {}
        }
    }

    /// Compose mode: the pill takes focus so the user can type (`on`), or goes back to never taking it.
    /// Returns whether it took effect (the native window may not exist yet).
    #[allow(clippy::cast_possible_wrap)]
    pub(in crate::machine_overlay) fn activatable(window: &slint::Window, on: bool) -> bool {
        let Some(hwnd) = hwnd(window) else {
            return false;
        };
        // SAFETY: plain Win32 calls on our own live window.
        unsafe {
            let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            let ex = if on {
                ex & !(WS_EX_NOACTIVATE as isize)
            } else {
                ex | WS_EX_NOACTIVATE as isize
            };
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex);
            if !on {
                return true;
            }
            ShowWindow(hwnd, SW_SHOW);
            SetForegroundWindow(hwnd) != 0
        }
    }

    /// Shows or hides the pill without activating it. A pill the helper hid (the agent pointed at it)
    /// comes back only once the pointer is off it.
    pub(in crate::machine_overlay) fn set_visible(window: &slint::Window, visible: bool) {
        let Some(hwnd) = hwnd(window) else {
            return;
        };
        // SAFETY: plain Win32 calls on our own live window; out pointers are valid locals.
        unsafe {
            let shown = IsWindowVisible(hwnd) != 0;
            if shown && visible {
                rescue(hwnd);
            }
            if shown == visible {
                return;
            }
            if !visible {
                ShowWindow(hwnd, SW_HIDE);
                return;
            }
            let mut cursor = POINT { x: 0, y: 0 };
            if let (true, Some(r)) = (GetCursorPos(&mut cursor) != 0, rect(hwnd)) {
                let over = cursor.x >= r.left
                    && cursor.x < r.right
                    && cursor.y >= r.top
                    && cursor.y < r.bottom;
                if over {
                    return;
                }
            }
            ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        }
    }

    #[cfg(test)]
    mod tests {
        use super::{clip, pill_window, rect, resize, IsZoomed, ShowWindow};
        use windows_sys::Win32::Graphics::Gdi::GetWindowRgnBox;
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            CreateWindowExW, DestroyWindow, SetLayeredWindowAttributes, LWA_ALPHA, SW_MAXIMIZE,
            WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT, WS_MAXIMIZEBOX,
            WS_POPUP,
        };

        /// A real window, fully transparent and never focused.
        #[test]
        fn a_maximized_pill_gets_its_size_back() {
            let class: Vec<u16> = "STATIC\0".encode_utf16().collect();
            let size = pill_window(1.5);
            assert_eq!(size, (780, 84));
            // SAFETY: a window of this thread, destroyed at the end; the out pointer is a valid local.
            unsafe {
                let hwnd = CreateWindowExW(
                    WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                    class.as_ptr(),
                    std::ptr::null(),
                    WS_POPUP | WS_MAXIMIZEBOX,
                    0,
                    0,
                    size.0,
                    size.1,
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    std::ptr::null(),
                );
                assert!(!hwnd.is_null());
                SetLayeredWindowAttributes(hwnd, 0, 0, LWA_ALPHA);
                ShowWindow(hwnd, SW_MAXIMIZE);
                let big = rect(hwnd).map(|r| (r.right - r.left, r.bottom - r.top));
                assert!(IsZoomed(hwnd) != 0 && big != Some(size));

                // Even while it is that large, only the pill shows.
                clip(hwnd, size);
                let mut shown = std::mem::zeroed();
                GetWindowRgnBox(hwnd, &mut shown);
                assert!(shown.right <= size.0 && shown.bottom <= size.1);

                assert!(resize(hwnd, size));
                let own = rect(hwnd).map(|r| (r.right - r.left, r.bottom - r.top));
                assert_eq!((IsZoomed(hwnd), own), (0, Some(size)));
                assert!(!resize(hwnd, size), "nothing left to do");
                DestroyWindow(hwnd);
            }
        }
    }
}

#[cfg(not(windows))]
mod imp {
    pub(in crate::machine_overlay) fn fit(_window: &slint::Window) {}

    pub(in crate::machine_overlay) fn activatable(window: &slint::Window, on: bool) -> bool {
        if on {
            let _ = window.show();
        }
        true
    }

    pub(in crate::machine_overlay) fn prepare(_window: &slint::Window) -> bool {
        true
    }

    pub(in crate::machine_overlay) fn set_visible(window: &slint::Window, visible: bool) {
        let _ = if visible {
            window.show()
        } else {
            window.hide()
        };
    }
}
