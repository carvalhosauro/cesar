//! The tools an agent can call, their JSON schemas, and argument parsing.

use serde_json::{Value, json};

pub struct ToolDef {
    pub name: &'static str,
    pub description: &'static str,
    pub schema: Value,
}

#[derive(Debug, Clone, PartialEq)]
pub enum NavTarget {
    Url(String),
    Back,
    Forward,
    Reload,
}

/// Animations `perf_animate` can step.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnimTarget {
    /// Folding the sidebar (its width animates, the page area follows).
    Fold,
}

/// A parsed tool call. `tab: None` = the agent window's active tab.
#[derive(Debug, Clone, PartialEq)]
pub enum Call {
    TabsList,
    TabOpen {
        url: Option<String>,
    },
    TabClose {
        tab: u64,
    },
    Navigate {
        tab: Option<u64>,
        to: NavTarget,
    },
    ReadPage {
        tab: Option<u64>,
        interactive_only: bool,
    },
    GetText {
        tab: Option<u64>,
    },
    Screenshot {
        tab: Option<u64>,
    },
    /// Starts recording the tab's page to a `.webm`.
    RecordStart {
        tab: Option<u64>,
        badge: bool,
    },
    /// Stops the recording and returns the file path.
    RecordStop,
    Click {
        tab: Option<u64>,
        r#ref: u32,
    },
    Type {
        tab: Option<u64>,
        r#ref: u32,
        text: String,
        submit: bool,
    },
    PressKey {
        tab: Option<u64>,
        key: String,
    },
    Scroll {
        tab: Option<u64>,
        r#ref: Option<u32>,
        dy: i32,
    },
    RunJs {
        tab: Option<u64>,
        code: String,
    },
    Console {
        tab: Option<u64>,
        clear: bool,
    },
    Network {
        tab: Option<u64>,
        clear: bool,
    },
    /// Steps an animation offscreen and times each frame.
    PerfAnimate {
        what: AnimTarget,
    },
    /// In-app performance counters (turns them on); does not open the agent window.
    PerfStats {
        reset: bool,
        /// Renders the agent window's page frame offscreen this many times and times it.
        frames: u32,
        /// Returns a PNG of the offscreen frame.
        picture: bool,
    },
}

fn tab_prop() -> Value {
    json!({"type": "integer", "description": "Tab id from tabs_list; omit for the active tab of the agent window."})
}

fn schema(props: Value, required: &[&str]) -> Value {
    let mut p = props;
    p["tab"] = tab_prop();
    json!({"type": "object", "properties": p, "required": required})
}

pub fn catalog() -> Vec<ToolDef> {
    vec![
        ToolDef {
            name: "tabs_list",
            description: "List the tabs of the Cesar agent window (id, title, url, active).",
            schema: json!({"type": "object", "properties": {}}),
        },
        ToolDef {
            name: "tab_open",
            description: "Open a new tab in the agent window (optionally at a URL or search text) and wait for it to load.",
            schema: json!({"type": "object", "properties": {"url": {"type": "string"}}}),
        },
        ToolDef {
            name: "tab_close",
            description: "Close a tab of the agent window.",
            schema: json!({"type": "object", "properties": {"tab": {"type": "integer"}}, "required": ["tab"]}),
        },
        ToolDef {
            name: "navigate",
            description: "Go to a URL (or search text) in a tab, or go back/forward/reload; waits for the page to load.",
            schema: schema(
                json!({"url": {"type": "string"}, "to": {"type": "string", "enum": ["back", "forward", "reload"]}}),
                &[],
            ),
        },
    ]
    .into_iter()
    .chain(page_tools())
    .collect()
}

/// Tools that read or act on a page.
fn page_tools() -> Vec<ToolDef> {
    vec![
        ToolDef {
            name: "read_page",
            description: "Compact accessibility-style outline of the visible page: one line per element with a [ref] to use in click/type/scroll.",
            schema: schema(json!({"interactive_only": {"type": "boolean"}}), &[]),
        },
        ToolDef {
            name: "get_text",
            description: "The page's readable text (up to 20000 characters).",
            schema: schema(json!({}), &[]),
        },
        ToolDef {
            name: "screenshot",
            description: "PNG screenshot of the visible part of the page.",
            schema: schema(json!({}), &[]),
        },
        ToolDef {
            name: "record_start",
            description: "Start recording the tab's page to a .webm video (max 5 min; stops by itself at the limit). The Cesar badge overlay is off unless badge:true. Finish with record_stop.",
            schema: schema(json!({"badge": {"type": "boolean"}}), &[]),
        },
        ToolDef {
            name: "record_stop",
            description: "Stop the recording started by record_start and return the path of the .webm file.",
            schema: json!({"type": "object", "properties": {}}),
        },
        ToolDef {
            name: "click",
            description: "Click the element with this ref (from read_page). Submitting a form asks the user first.",
            schema: schema(json!({"ref": {"type": "integer"}}), &["ref"]),
        },
        ToolDef {
            name: "type",
            description: "Replace the text of the field with this ref; submit:true then submits its form (asks the user first).",
            schema: schema(
                json!({"ref": {"type": "integer"}, "text": {"type": "string"}, "submit": {"type": "boolean"}}),
                &["ref", "text"],
            ),
        },
        ToolDef {
            name: "press_key",
            description: "Press a key on the focused element (Enter, Escape, Tab, ArrowDown, …).",
            schema: schema(json!({"key": {"type": "string"}}), &["key"]),
        },
        ToolDef {
            name: "scroll",
            description: "Scroll the page by dy pixels, or bring the element with this ref into view.",
            schema: schema(json!({"ref": {"type": "integer"}, "dy": {"type": "integer"}}), &[]),
        },
        ToolDef {
            name: "run_js",
            description: "Run JavaScript in the page and return the result as JSON.",
            schema: schema(json!({"code": {"type": "string"}}), &["code"]),
        },
        ToolDef {
            name: "console",
            description: "Recent console messages and page errors of a tab (clear:true empties the buffer).",
            schema: schema(json!({"clear": {"type": "boolean"}}), &[]),
        },
        ToolDef {
            name: "network",
            description: "Recent network requests of a tab with method, status and type (clear:true empties the buffer).",
            schema: schema(json!({"clear": {"type": "boolean"}}), &[]),
        },
        ToolDef {
            name: "perf_stats",
            description: "Cesar's own performance counters (sidebar redraws, session saves, frame times, startup) and its PID; reset:true clears them. frames:N renders the agent window's page frame offscreen N times (max 600) and times it; picture:true returns that frame as PNG.",
            schema: json!({"type": "object", "properties": {"reset": {"type": "boolean"}, "frames": {"type": "integer"}, "picture": {"type": "boolean"}}}),
        },
        ToolDef {
            name: "perf_animate",
            description: "Steps a Cesar UI animation offscreen in the agent window (what: \"fold\" = folding the sidebar) and times each frame: layout, snapshot and render. Frames over 16.7 ms would drop at 60 Hz.",
            schema: json!({"type": "object", "properties": {"what": {"type": "string", "enum": ["fold"]}}, "required": ["what"]}),
        },
    ]
}

fn opt_u64(args: &Value, key: &str) -> Result<Option<u64>, String> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => v
            .as_u64()
            .map(Some)
            .ok_or_else(|| format!("`{key}` must be a non-negative integer")),
    }
}

fn req_u32(args: &Value, key: &str) -> Result<u32, String> {
    args.get(key)
        .and_then(Value::as_u64)
        .and_then(|n| u32::try_from(n).ok())
        .ok_or_else(|| format!("`{key}` is required (an integer)"))
}

fn req_str(args: &Value, key: &str) -> Result<String, String> {
    match args.get(key).and_then(Value::as_str) {
        Some(s) if !s.trim().is_empty() => Ok(s.to_string()),
        _ => Err(format!("`{key}` is required (a non-empty string)")),
    }
}

fn flag(args: &Value, key: &str) -> bool {
    args.get(key).and_then(Value::as_bool).unwrap_or(false)
}

fn opt_bool(args: &Value, key: &str) -> Result<bool, String> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(false),
        Some(v) => v.as_bool().ok_or_else(|| format!("`{key}` must be a boolean")),
    }
}

/// Upper bound of `perf_stats` `frames`: each one is a synchronous render on the UI thread.
const MAX_PERF_FRAMES: u64 = 600;

fn parse_perf_stats(args: &Value) -> Call {
    Call::PerfStats {
        reset: flag(args, "reset"),
        frames: args
            .get("frames")
            .and_then(Value::as_u64)
            .map_or(0, |n| n.min(MAX_PERF_FRAMES) as u32),
        picture: flag(args, "picture"),
    }
}

fn parse_nav_target(args: &Value) -> Result<NavTarget, String> {
    match (args.get("url"), args.get("to").and_then(Value::as_str)) {
        (Some(_), _) => Ok(NavTarget::Url(req_str(args, "url")?)),
        (None, Some("back")) => Ok(NavTarget::Back),
        (None, Some("forward")) => Ok(NavTarget::Forward),
        (None, Some("reload")) => Ok(NavTarget::Reload),
        (None, Some(other)) => Err(format!("`to` must be back, forward or reload, not `{other}`")),
        (None, None) => Err("give `url` or `to`".into()),
    }
}

pub fn parse_call(name: &str, args: &Value) -> Result<Call, String> {
    let tab = opt_u64(args, "tab")?;
    Ok(match name {
        "tabs_list" => Call::TabsList,
        "tab_open" => Call::TabOpen {
            url: args
                .get("url")
                .and_then(Value::as_str)
                .map(str::to_string)
                .filter(|u| !u.trim().is_empty()),
        },
        "tab_close" => Call::TabClose {
            tab: tab.ok_or("`tab` is required")?,
        },
        "navigate" => Call::Navigate {
            tab,
            to: parse_nav_target(args)?,
        },
        "read_page" => Call::ReadPage {
            tab,
            interactive_only: flag(args, "interactive_only"),
        },
        "get_text" => Call::GetText { tab },
        "screenshot" => Call::Screenshot { tab },
        "record_start" => Call::RecordStart {
            tab,
            badge: opt_bool(args, "badge")?,
        },
        "record_stop" => Call::RecordStop,
        "click" => Call::Click {
            tab,
            r#ref: req_u32(args, "ref")?,
        },
        "type" => Call::Type {
            tab,
            r#ref: req_u32(args, "ref")?,
            text: args
                .get("text")
                .and_then(Value::as_str)
                .ok_or("`text` is required (a string)")?
                .to_string(),
            submit: flag(args, "submit"),
        },
        "press_key" => Call::PressKey {
            tab,
            key: req_str(args, "key")?,
        },
        "scroll" => Call::Scroll {
            tab,
            r#ref: args
                .get("ref")
                .and_then(Value::as_u64)
                .and_then(|n| u32::try_from(n).ok()),
            dy: args
                .get("dy")
                .and_then(Value::as_i64)
                .unwrap_or(0)
                .clamp(-100_000, 100_000) as i32,
        },
        "run_js" => Call::RunJs {
            tab,
            code: req_str(args, "code")?,
        },
        "console" => Call::Console {
            tab,
            clear: flag(args, "clear"),
        },
        "network" => Call::Network {
            tab,
            clear: flag(args, "clear"),
        },
        "perf_stats" => parse_perf_stats(args),
        "perf_animate" => match args.get("what").and_then(Value::as_str) {
            Some("fold") => Call::PerfAnimate { what: AnimTarget::Fold },
            _ => return Err("`what` must be \"fold\"".into()),
        },
        other => return Err(format!("unknown tool `{other}`")),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn catalog_has_all_tools() {
        let names: Vec<&str> = catalog().iter().map(|t| t.name).collect();
        assert_eq!(
            names,
            [
                "tabs_list",
                "tab_open",
                "tab_close",
                "navigate",
                "read_page",
                "get_text",
                "screenshot",
                "record_start",
                "record_stop",
                "click",
                "type",
                "press_key",
                "scroll",
                "run_js",
                "console",
                "network",
                "perf_stats",
                "perf_animate"
            ]
        );
        for t in catalog() {
            assert_eq!(t.schema["type"], "object", "{}", t.name);
            assert!(!t.description.is_empty());
        }
    }

    #[test]
    fn record_start_parses_badge_and_tab() {
        assert_eq!(
            parse_call("record_start", &json!({"badge": true, "tab": 3})),
            Ok(Call::RecordStart {
                tab: Some(3),
                badge: true
            })
        );
        assert_eq!(
            parse_call("record_start", &json!({})),
            Ok(Call::RecordStart {
                tab: None,
                badge: false
            })
        );
    }

    #[test]
    fn record_start_rejects_a_non_boolean_badge() {
        let err = parse_call("record_start", &json!({"badge": "sim"})).unwrap_err();
        assert!(err.contains("badge"), "{err}");
    }

    #[test]
    fn record_stop_takes_no_arguments() {
        assert_eq!(parse_call("record_stop", &json!({})), Ok(Call::RecordStop));
    }

    #[test]
    fn parse_perf_animate() {
        assert_eq!(
            parse_call("perf_animate", &json!({"what": "fold"})),
            Ok(Call::PerfAnimate { what: AnimTarget::Fold })
        );
        assert!(parse_call("perf_animate", &json!({"what": "spin"})).is_err());
        assert!(parse_call("perf_animate", &json!({})).is_err());
    }

    #[test]
    fn parse_perf_stats() {
        let plain = Call::PerfStats {
            reset: false,
            frames: 0,
            picture: false,
        };
        assert_eq!(parse_call("perf_stats", &json!({})), Ok(plain));
        assert_eq!(
            parse_call("perf_stats", &json!({"reset": true, "frames": 30, "picture": true})),
            Ok(Call::PerfStats {
                reset: true,
                frames: 30,
                picture: true
            })
        );
        // At most 600 frames: a typo must not freeze the app for minutes.
        assert!(matches!(
            parse_call("perf_stats", &json!({"frames": 100_000})),
            Ok(Call::PerfStats { frames: 600, .. })
        ));
    }

    #[test]
    #[expect(clippy::cognitive_complexity, reason = "flat table of matches! assertions")]
    fn parse_call_accepts_valid() {
        assert!(matches!(
            parse_call("navigate", &json!({"url": "github.com"})),
            Ok(Call::Navigate { tab: None, to: NavTarget::Url(u) }) if u == "github.com"
        ));
        assert!(matches!(
            parse_call("navigate", &json!({"to": "back", "tab": 4})),
            Ok(Call::Navigate {
                tab: Some(4),
                to: NavTarget::Back
            })
        ));
        assert!(matches!(
            parse_call("click", &json!({"ref": 3})),
            Ok(Call::Click { tab: None, r#ref: 3 })
        ));
        assert!(matches!(
            parse_call("type", &json!({"ref": 1, "text": "oi", "submit": true})),
            Ok(Call::Type {
                r#ref: 1,
                submit: true,
                ..
            })
        ));
        assert!(matches!(parse_call("tabs_list", &json!({})), Ok(Call::TabsList)));
        assert!(matches!(
            parse_call("tab_open", &json!({})),
            Ok(Call::TabOpen { url: None })
        ));
        assert!(matches!(
            parse_call("read_page", &json!({})),
            Ok(Call::ReadPage {
                tab: None,
                interactive_only: false
            })
        ));
    }

    #[test]
    fn parse_call_rejects_bad_args() {
        assert!(parse_call("fly", &json!({})).is_err());
        assert!(parse_call("click", &json!({})).is_err());
        assert!(parse_call("click", &json!({"ref": "x"})).is_err());
        assert!(parse_call("navigate", &json!({})).is_err());
        assert!(parse_call("navigate", &json!({"to": "sideways"})).is_err());
        assert!(parse_call("navigate", &json!({"url": "  "})).is_err());
        assert!(parse_call("type", &json!({"ref": 1})).is_err());
        assert!(parse_call("tab_close", &json!({})).is_err());
        assert!(parse_call("run_js", &json!({"code": ""})).is_err());
    }
}
