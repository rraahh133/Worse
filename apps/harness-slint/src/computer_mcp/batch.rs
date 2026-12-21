//! `actions`: several input steps in one tool call, with one look at the screen at the end. Every step runs
//! through the same code as its single tool, and all steps are checked before the first one moves anything.

use super::{json, key_of, look, text, Server, Value};

/// Most steps one call may carry.
const MAX_STEPS: usize = 20;

#[derive(Debug)]
pub(super) struct Step {
    /// Single-tool name: click, move, drag, scroll, type, key, wait.
    pub tool: &'static str,
    pub args: Value,
}

fn need(step: &Value, keys: &[&str]) -> Result<(), String> {
    for key in keys {
        if step.get(*key).and_then(Value::as_f64).is_none() {
            return Err(format!("missing number {key}"));
        }
    }
    Ok(())
}

fn word(step: &Value, key: &str) -> Result<String, String> {
    step.get(key)
        .and_then(Value::as_str)
        .map(str::to_owned)
        .ok_or_else(|| format!("missing {key}"))
}

/// Checks and normalises the steps (`double` and `right` become clicks).
pub(super) fn plan(steps: Option<&Value>) -> Result<Vec<Step>, String> {
    let steps = steps
        .and_then(Value::as_array)
        .ok_or_else(|| "steps must be a list".to_owned())?;
    if steps.is_empty() || steps.len() > MAX_STEPS {
        return Err(format!("give 1 to {MAX_STEPS} steps"));
    }
    steps
        .iter()
        .enumerate()
        .map(|(i, step)| check(step).map_err(|e| format!("step {}: {e}", i + 1)))
        .collect()
}

fn check(step: &Value) -> Result<Step, String> {
    let kind = step.get("do").and_then(Value::as_str).unwrap_or_default();
    let mut args = step.clone();
    let tool = match kind {
        "click" | "double" | "right" => {
            need(step, &["x", "y"])?;
            if kind == "double" {
                args["count"] = json!(2);
            } else if kind == "right" {
                args["button"] = json!("right");
            }
            "click"
        }
        "move" | "scroll" => {
            need(step, &["x", "y"])?;
            if kind == "move" {
                "move"
            } else {
                "scroll"
            }
        }
        "drag" => {
            need(step, &["x", "y", "to_x", "to_y"])?;
            "drag"
        }
        "type" => {
            word(step, "text")?;
            "type"
        }
        "key" => {
            for name in word(step, "keys")?.split(['+', ' ']) {
                if !name.is_empty() {
                    key_of(name)?;
                }
            }
            "key"
        }
        "wait" => {
            need(step, &["ms"])?;
            "wait"
        }
        other => return Err(format!("unknown step \"{other}\"")),
    };
    Ok(Step { tool, args })
}

impl Server {
    pub(super) fn batch(&mut self, args: &Value) -> Result<Value, String> {
        let steps = plan(args.get("steps"))?;
        let mut done = Vec::new();
        let mut failed = None;
        for (i, step) in steps.iter().enumerate() {
            // 每一步前都检查焦点：批处理中途用户给 agent 发消息，Harness 会跳到前面。
            let run = super::focus::guard(step.tool, &step.args, args)
                .and_then(|()| self.step(step.tool, &step.args));
            match run {
                Ok(said) => done.push(said),
                Err(error) => {
                    failed = Some(format!("Step {} ({}) failed: {error}", i + 1, step.tool));
                    break;
                }
            }
        }
        let mut said = format!(
            "{} of {} steps done: {}",
            done.len(),
            steps.len(),
            done.join("; ")
        );
        if let Some(failed) = &failed {
            said = format!("{failed}. {said}");
        }
        let mut result = if look(args) {
            self.after(&said, args)?
        } else {
            text(&said)
        };
        if failed.is_some() {
            result["isError"] = json!(true);
        }
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;

    #[test]
    fn steps_are_checked_before_anything_runs() {
        let ok = plan(Some(&json!([
            {"do": "double", "x": 1, "y": 2},
            {"do": "right", "x": 1, "y": 2},
            {"do": "type", "text": "hi"},
            {"do": "key", "keys": "ctrl+s enter"},
            {"do": "wait", "ms": 100}
        ])))
        .unwrap();
        let tools: Vec<_> = ok.iter().map(|s| s.tool).collect();
        assert_eq!(tools, ["click", "click", "type", "key", "wait"]);
        assert_eq!(ok[0].args["count"], 2);
        assert_eq!(ok[1].args["button"], "right");

        let bad = plan(Some(
            &json!([{"do": "type", "text": "a"}, {"do": "click", "x": 1}]),
        ));
        assert_eq!(bad.unwrap_err(), "step 2: missing number y");
        assert!(plan(Some(&json!([{"do": "key", "keys": "ctrl+nope"}]))).is_err());
        assert!(plan(Some(&json!([{"do": "fly"}]))).is_err());
        assert!(plan(Some(&json!([]))).is_err());
        assert!(plan(Some(&json!(vec![json!({"do": "wait", "ms": 1}); 21]))).is_err());
        assert!(plan(None).is_err());
    }
}
