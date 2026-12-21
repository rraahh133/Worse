//! `elements` tool: the clickable controls of the window in front, read through Windows UI Automation,
//! with their centres in screenshot pixels, so an agent can click by name instead of reading the image.

use serde_json::Value;

use super::capture;
use super::helpers::text;
use super::marks::{self, Mark};
use super::Server;

/// Most controls listed in one answer.
const MAX_LISTED: usize = 300;
/// Most elements read from the tree (a browser page can have thousands).
#[cfg(windows)]
const MAX_SCANNED: i32 = 4000;

/// One on-screen control, in screen pixels.
pub(super) struct Control {
    pub kind: &'static str,
    pub name: String,
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

/// Name of an interactive UI Automation control type; `None` for everything else (text, panes, groups).
#[cfg_attr(not(windows), allow(dead_code))]
fn kind_name(id: i32) -> Option<&'static str> {
    Some(match id {
        50000 => "Button",
        50002 => "CheckBox",
        50003 => "ComboBox",
        50004 => "Edit",
        50005 => "Link",
        50007 => "ListItem",
        50011 => "MenuItem",
        50013 => "RadioButton",
        50015 => "Slider",
        50019 => "Tab",
        50024 => "TreeItem",
        50031 => "SplitButton",
        _ => return None,
    })
}

impl Server {
    pub(super) fn elements(&mut self, args: &Value) -> Result<Value, String> {
        let filter = args
            .get("filter")
            .and_then(Value::as_str)
            .map(str::to_lowercase)
            .unwrap_or_default();
        let image = args.get("image").and_then(Value::as_bool) == Some(true);
        // With an image the marks belong to a fresh capture, so they match the picture the model gets.
        let mut shot = if image {
            Some(capture::grab(self.monitor)?)
        } else {
            None
        };
        let frame = match &shot {
            Some(shot) => shot.frame,
            None => self.frame()?,
        };
        let (width, height) = match &shot {
            Some(shot) => (
                f64::from(shot.image.width()),
                f64::from(shot.image.height()),
            ),
            None => (f64::from(self.shot.0), f64::from(self.shot.1)),
        };
        let mut lines = Vec::new();
        let mut list = Vec::new();
        for c in controls()? {
            if !filter.is_empty() && !c.name.to_lowercase().contains(&filter) {
                continue;
            }
            let mark = Mark {
                left: (f64::from(c.left) - f64::from(frame.x)) * frame.scale,
                top: (f64::from(c.top) - f64::from(frame.y)) * frame.scale,
                right: (f64::from(c.right) - f64::from(frame.x)) * frame.scale,
                bottom: (f64::from(c.bottom) - f64::from(frame.y)) * frame.scale,
            };
            let (x, y) = mark.centre();
            if x < 0.0 || y < 0.0 || x >= width || y >= height {
                continue;
            }
            if list.len() >= MAX_LISTED {
                lines.push(format!("(first {MAX_LISTED} shown; pass filter to narrow)"));
                break;
            }
            list.push(mark);
            let name: String = c.name.chars().take(80).collect();
            lines.push(format!(
                "[{}] {} \"{}\" at {},{} ({}x{})",
                list.len(),
                c.kind,
                name.replace('\n', " "),
                x.round(),
                y.round(),
                (mark.right - mark.left).round(),
                (mark.bottom - mark.top).round()
            ));
        }
        if list.is_empty() {
            return Ok(text(
                "No matching controls in the window in front (some apps expose none; use the screenshot).",
            ));
        }
        let head = "Controls of the window in front, numbered; click one with mark: N (in click or actions) \
or with its centre in pixels of the last image";
        let body = format!("{head}:\n{}", lines.join("\n"));
        let drawn = list.len().min(marks::MAX_DRAWN);
        self.marks.set(list.clone(), frame);
        let Some(mut shot) = shot.take() else {
            return Ok(text(&body));
        };
        marks::draw(&mut shot.image, &list);
        let note = format!("{body}\nThe image shows boxes 1-{drawn} with their numbers.");
        self.deliver(shot, false, &note)
    }
}

#[cfg(not(windows))]
fn controls() -> Result<Vec<Control>, String> {
    Err("elements is only available on Windows; use the screenshot".to_owned())
}

#[cfg(windows)]
#[allow(unsafe_code)]
fn controls() -> Result<Vec<Control>, String> {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED,
    };
    use windows::Win32::UI::Accessibility::{
        AutomationElementMode_None, CUIAutomation, IUIAutomation, TreeScope_Descendants,
        UIA_BoundingRectanglePropertyId, UIA_ControlTypePropertyId, UIA_IsEnabledPropertyId,
        UIA_IsOffscreenPropertyId, UIA_NamePropertyId,
    };
    let err = |e: windows::core::Error| e.message();
    // SAFETY: plain Win32/COM calls; every returned interface is reference counted by the `windows`
    // crate and the HWND only identifies the foreground window (UI Automation checks it).
    unsafe {
        // 已初始化（或线程是 STA）时返回 S_FALSE / RPC_E_CHANGED_MODE，两者都可以继续使用 COM。
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let hwnd = windows_sys::Win32::UI::WindowsAndMessaging::GetForegroundWindow();
        if hwnd.is_null() {
            return Err("no window in front".to_owned());
        }
        let uia: IUIAutomation =
            CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).map_err(err)?;
        let root = uia.ElementFromHandle(HWND(hwnd)).map_err(err)?;
        let cache = uia.CreateCacheRequest().map_err(err)?;
        for id in [
            UIA_NamePropertyId,
            UIA_ControlTypePropertyId,
            UIA_BoundingRectanglePropertyId,
            UIA_IsOffscreenPropertyId,
            UIA_IsEnabledPropertyId,
        ] {
            cache.AddProperty(id).map_err(err)?;
        }
        cache
            .SetAutomationElementMode(AutomationElementMode_None)
            .map_err(err)?;
        let found = root
            .FindAllBuildCache(
                TreeScope_Descendants,
                &uia.ControlViewCondition().map_err(err)?,
                &cache,
            )
            .map_err(err)?;
        let mut out = Vec::new();
        for i in 0..found.Length().map_err(err)?.min(MAX_SCANNED) {
            let Ok(e) = found.GetElement(i) else { continue };
            let Some(kind) = e.CachedControlType().ok().and_then(|t| kind_name(t.0)) else {
                continue;
            };
            if e.CachedIsOffscreen()
                .is_ok_and(windows::core::BOOL::as_bool)
                || !e.CachedIsEnabled().is_ok_and(windows::core::BOOL::as_bool)
            {
                continue;
            }
            let Ok(r) = e.CachedBoundingRectangle() else {
                continue;
            };
            if r.right <= r.left || r.bottom <= r.top {
                continue;
            }
            let name = e.CachedName().map(|s| s.to_string()).unwrap_or_default();
            if name.trim().is_empty() && kind != "Edit" {
                continue;
            }
            out.push(Control {
                kind,
                name,
                left: r.left,
                top: r.top,
                right: r.right,
                bottom: r.bottom,
            });
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::kind_name;

    #[test]
    fn only_interactive_kinds_have_names() {
        assert_eq!(kind_name(50000), Some("Button"));
        assert_eq!(kind_name(50004), Some("Edit"));
        assert_eq!(kind_name(50020), None);
    }
}
