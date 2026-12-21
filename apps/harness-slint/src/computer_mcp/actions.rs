use super::{
    glide, int, key_of, num, pause, text, typed_preview, Axis, Button, Coordinate, Direction,
    Duration, Keyboard, Mouse, Server, Value,
};

/// Longest `wait` step.
const WAIT_MAX_MS: u64 = 5_000;

impl Server {
    /// Runs one input action and says what it did (the caller adds the screen after it).
    pub(super) fn step(&mut self, tool: &str, args: &Value) -> Result<String, String> {
        match tool {
            "click" => self.click(args),
            "move" => self.move_to(args),
            "drag" => self.drag(args),
            "scroll" => self.scroll(args),
            "type" => self.type_text(args),
            "key" => self.keys(args),
            "wait" => {
                let ms = args
                    .get("ms")
                    .and_then(Value::as_u64)
                    .unwrap_or(0)
                    .min(WAIT_MAX_MS);
                std::thread::sleep(Duration::from_millis(ms));
                Ok(format!("Waited {ms} ms"))
            }
            other => Err(format!("unknown tool {other}")),
        }
    }

    fn move_to(&mut self, args: &Value) -> Result<String, String> {
        let (x, y) = self.point(args)?;
        let at = (num(args, "x")?, num(args, "y")?);
        self.emit("move", Some(at), &format!("to {}, {}", at.0, at.1));
        glide(self.input()?, x, y)?;
        Ok(format!("Moved to {}, {}", at.0, at.1))
    }

    fn click(&mut self, args: &Value) -> Result<String, String> {
        let (x, y) = self.point(args)?;
        let button = match args.get("button").and_then(Value::as_str).unwrap_or("left") {
            "right" => Button::Right,
            "middle" => Button::Middle,
            _ => Button::Left,
        };
        let count = int(args, "count", 1).clamp(1, 3);
        let at = (num(args, "x")?, num(args, "y")?);
        let (kind, name) = match (button, count) {
            (Button::Right, _) => ("right", "right"),
            (Button::Middle, _) => ("click", "middle"),
            (_, 1) => ("click", "left"),
            _ => ("double", "left"),
        };
        self.emit(kind, Some(at), &format!("{name} at {}, {}", at.0, at.1));
        let input = self.input()?;
        glide(input, x, y)?;
        activate(x, y);
        pause();
        for _ in 0..count {
            input
                .button(button, Direction::Click)
                .map_err(|e| e.to_string())?;
        }
        Ok(format!("Clicked {count} time(s) at {}, {}", at.0, at.1))
    }

    fn drag(&mut self, args: &Value) -> Result<String, String> {
        let (x, y) = self.point(args)?;
        let (tx, ty) = self.map(num(args, "to_x")?, num(args, "to_y")?)?;
        let from = (num(args, "x")?, num(args, "y")?);
        let to = (num(args, "to_x")?, num(args, "to_y")?);
        self.emit(
            "drag",
            Some(from),
            &format!("from {}, {} to {}, {}", from.0, from.1, to.0, to.1),
        );
        glide(self.input()?, x, y)?;
        activate(x, y);
        pause();
        self.emit("drop", Some(to), &format!("at {}, {}", to.0, to.1));
        let input = self.input()?;
        input
            .button(Button::Left, Direction::Press)
            .map_err(|e| e.to_string())?;
        for step in 1..=12 {
            let px = x + (tx - x) * step / 12;
            let py = y + (ty - y) * step / 12;
            input
                .move_mouse(px, py, Coordinate::Abs)
                .map_err(|e| e.to_string())?;
            std::thread::sleep(Duration::from_millis(25));
        }
        input
            .button(Button::Left, Direction::Release)
            .map_err(|e| e.to_string())?;
        Ok(format!("Dragged to {}, {}", to.0, to.1))
    }

    fn scroll(&mut self, args: &Value) -> Result<String, String> {
        let (x, y) = self.point(args)?;
        let dx = i32::try_from(int(args, "dx", 0)).unwrap_or(0);
        let dy = i32::try_from(int(args, "dy", 0)).unwrap_or(0);
        let at = (num(args, "x")?, num(args, "y")?);
        let way = match (dy, dx) {
            (d, _) if d > 0 => format!("down {d}"),
            (d, _) if d < 0 => format!("up {}", -d),
            (_, d) if d > 0 => format!("right {d}"),
            (_, d) => format!("left {}", -d),
        };
        self.emit("scroll", Some(at), &format!("{way} at {}, {}", at.0, at.1));
        let input = self.input()?;
        glide(input, x, y)?;
        pause();
        if dy != 0 {
            input
                .scroll(dy, Axis::Vertical)
                .map_err(|e| e.to_string())?;
        }
        if dx != 0 {
            input
                .scroll(dx, Axis::Horizontal)
                .map_err(|e| e.to_string())?;
        }
        Ok(format!("Scrolled {way}"))
    }

    fn type_text(&mut self, args: &Value) -> Result<String, String> {
        let value = args
            .get("text")
            .and_then(Value::as_str)
            .ok_or_else(|| "missing text".to_owned())?
            .to_owned();
        let mode = super::typing::Mode::parse(args.get("mode").and_then(Value::as_str))?;
        self.emit("type", None, &format!("“{}”", typed_preview(&value)));
        super::typing::type_text(self.input()?, &value, mode)?;
        Ok(format!("Typed {} characters", value.chars().count()))
    }

    fn keys(&mut self, args: &Value) -> Result<String, String> {
        let keys = args
            .get("keys")
            .and_then(Value::as_str)
            .ok_or_else(|| "missing keys".to_owned())?
            .to_owned();
        let combos = keys
            .split_whitespace()
            .map(|combo| combo.split('+').map(key_of).collect::<Result<Vec<_>, _>>())
            .collect::<Result<Vec<_>, _>>()?;
        self.emit("key", None, &keys);
        let input = self.input()?;
        for combo in combos {
            let Some((last, mods)) = combo.split_last() else {
                continue;
            };
            for m in mods {
                input.key(*m, Direction::Press).map_err(|e| e.to_string())?;
            }
            let result = input
                .key(*last, Direction::Click)
                .map_err(|e| e.to_string());
            for m in mods.iter().rev() {
                let _ = input.key(*m, Direction::Release);
            }
            result?;
            pause();
        }
        Ok(format!("Pressed {keys}"))
    }

    pub(super) fn windows(&self) -> Result<Value, String> {
        let windows = xcap::Window::all().map_err(|e| e.to_string())?;
        let mut lines = Vec::new();
        for w in windows {
            if w.is_minimized().unwrap_or(false) {
                continue;
            }
            let title = w.title().unwrap_or_default();
            if title.trim().is_empty() {
                continue;
            }
            let (x, y) = (w.x().unwrap_or_default(), w.y().unwrap_or_default());
            let (width, height) = (
                w.width().unwrap_or_default(),
                w.height().unwrap_or_default(),
            );
            let shot = self.frame.map_or_else(String::new, |f| {
                format!(
                    " | screenshot {},{} {}x{}",
                    (f64::from(x - f.x) * f.scale).round(),
                    (f64::from(y - f.y) * f.scale).round(),
                    (f64::from(width) * f.scale).round(),
                    (f64::from(height) * f.scale).round()
                )
            });
            lines.push(format!(
                "{title} [{}]{} screen {x},{y} {width}x{height}{shot}",
                w.app_name().unwrap_or_default(),
                if w.is_focused().unwrap_or(false) {
                    " (focused)"
                } else {
                    ""
                }
            ));
        }
        Ok(text(&lines.join("\n")))
    }

    pub(super) fn cursor(&mut self) -> Result<Value, String> {
        let frame = self.frame;
        let (x, y) = self.input()?.location().map_err(|e| e.to_string())?;
        Ok(match frame {
            Some(f) => text(&format!(
                "{}, {}",
                (f64::from(x - f.x) * f.scale).round(),
                (f64::from(y - f.y) * f.scale).round()
            )),
            None => text(&format!(
                "screen {x}, {y} (take a screenshot to map coordinates)"
            )),
        })
    }
}

/// Brings the window under the pointer to the front before a click or drag starts there.
// 修复：Harness 在前台时，点到别的窗口的第一下只会激活那个窗口，有些网页（例如棋盘）会吞掉这一下，
// 模型只能再点一次；现在先把窗口切到前台，等它就绪再按键。
fn activate(x: i32, y: i32) {
    if super::overlay::bring_forward(x, y) {
        std::thread::sleep(Duration::from_millis(120));
    }
}
