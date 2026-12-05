//! MCP over stdio (JSON-RPC 2.0, one message per line), as spoken by `cesar-mcp`.

use serde_json::{Value, json};

use super::protocol::{Content, Reply};
use super::tools::catalog;

pub const PROTOCOL_VERSION: &str = "2025-06-18";
/// How long the bridge waits for Cesar's reply: longer than the 120 s confirmation
/// plus a 30 s page load plus margins.
pub const BRIDGE_TIMEOUT_SECS: u64 = 200;

/// What the bridge does with one incoming line.
#[derive(Debug)]
pub enum Step {
    /// Answer on stdout right away.
    Reply(Value),
    /// Send the tool call to Cesar; answer with `tool_result` under this id.
    Forward {
        id: Value,
        call_name: String,
        args: Value,
    },
    Ignore,
}

fn ok(id: Value, result: Value) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "result": result})
}

fn err(id: Value, code: i64, message: &str) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}})
}

pub fn handle_message(line: &str) -> Step {
    let Ok(msg) = serde_json::from_str::<Value>(line) else {
        return Step::Reply(err(Value::Null, -32700, "parse error"));
    };
    let method = msg.get("method").and_then(Value::as_str).unwrap_or_default();
    let Some(id) = msg.get("id").cloned() else {
        return Step::Ignore; // notifications (initialized, cancelled…) need no answer
    };
    match method {
        "initialize" => Step::Reply(ok(
            id,
            json!({
                "protocolVersion": PROTOCOL_VERSION,
                "capabilities": {"tools": {}},
                "serverInfo": {"name": "cesar", "version": env!("CARGO_PKG_VERSION")},
                "instructions": "Drive the Cesar browser's agent window. Start with tabs_list or tab_open, read_page to get [ref]s, then click/type. Form submits and downloads ask the user."
            }),
        )),
        "ping" => Step::Reply(ok(id, json!({}))),
        "tools/list" => {
            let tools: Vec<Value> = catalog()
                .into_iter()
                .map(|t| json!({"name": t.name, "description": t.description, "inputSchema": t.schema}))
                .collect();
            Step::Reply(ok(id, json!({"tools": tools})))
        }
        "tools/call" => {
            let params = msg.get("params").cloned().unwrap_or(Value::Null);
            match params.get("name").and_then(Value::as_str) {
                Some(name) => Step::Forward {
                    id,
                    call_name: name.to_string(),
                    args: params.get("arguments").cloned().unwrap_or_else(|| json!({})),
                },
                None => Step::Reply(err(id, -32602, "tools/call needs params.name")),
            }
        }
        _ => Step::Reply(err(id, -32601, "method not found")),
    }
}

/// MCP `CallToolResult` for a reply from Cesar.
pub fn tool_result(reply: &Reply) -> Value {
    match reply {
        Reply::Ok(contents) => {
            let content: Vec<Value> = contents
                .iter()
                .map(|c| match c {
                    Content::Text { text } => json!({"type": "text", "text": text}),
                    Content::Image { png_base64 } => {
                        json!({"type": "image", "data": png_base64, "mimeType": "image/png"})
                    }
                })
                .collect();
            json!({"content": content, "isError": false})
        }
        Reply::Err(e) => json!({"content": [{"type": "text", "text": e}], "isError": true}),
    }
}

pub fn closed_app_result() -> Value {
    tool_result(&Reply::Err(
        "Cesar não está aberto. Abra o Cesar e tente de novo.".into(),
    ))
}

/// Cesar was reached but did not answer in time: the action may already have happened.
pub fn no_reply_result(secs: u64) -> Value {
    tool_result(&Reply::Err(format!(
        "Cesar não respondeu em {secs} s; a ação pode ter sido executada. Confira com read_page ou tabs_list antes de repetir."
    )))
}

/// The JSON-RPC response carrying a tool result.
pub fn call_response(id: Value, result: Value) -> Value {
    ok(id, result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::protocol::{Content, Reply};
    use serde_json::json;

    fn reply(step: Step) -> serde_json::Value {
        match step {
            Step::Reply(v) => v,
            other => panic!("expected reply, got {other:?}"),
        }
    }

    #[test]
    fn initialize_reply() {
        let v = reply(handle_message(
            r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"t","version":"1"}}}"#,
        ));
        assert_eq!(v["id"], 1);
        assert_eq!(v["jsonrpc"], "2.0");
        assert_eq!(v["result"]["protocolVersion"], "2025-06-18");
        assert!(v["result"]["capabilities"]["tools"].is_object());
        assert_eq!(v["result"]["serverInfo"]["name"], "cesar");
    }

    #[test]
    fn tools_list_reply_has_input_schemas() {
        let v = reply(handle_message(r#"{"jsonrpc":"2.0","id":"a","method":"tools/list"}"#));
        assert_eq!(v["id"], "a");
        let tools = v["result"]["tools"].as_array().unwrap();
        assert_eq!(tools.len(), 14);
        assert!(
            tools
                .iter()
                .all(|t| t["inputSchema"]["type"] == "object" && t["name"].is_string())
        );
    }

    #[test]
    fn call_is_forwarded() {
        let step = handle_message(
            r#"{"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"click","arguments":{"ref":2}}}"#,
        );
        match step {
            Step::Forward { id, call_name, args } => {
                assert_eq!(id, json!(5));
                assert_eq!(call_name, "click");
                assert_eq!(args, json!({"ref": 2}));
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn notification_is_ignored() {
        assert!(matches!(
            handle_message(r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#),
            Step::Ignore
        ));
    }

    #[test]
    fn unknown_method_is_error() {
        let v = reply(handle_message(r#"{"jsonrpc":"2.0","id":3,"method":"resources/list"}"#));
        assert_eq!(v["error"]["code"], -32601);
        assert_eq!(v["id"], 3);
    }

    #[test]
    fn bad_json_is_parse_error() {
        let v = reply(handle_message("{nope"));
        assert_eq!(v["error"]["code"], -32700);
        assert!(v["id"].is_null());
    }

    #[test]
    fn image_reply_maps_to_mcp_image() {
        let r = tool_result(&Reply::Ok(vec![
            Content::text("hi"),
            Content::Image {
                png_base64: "AA==".into(),
            },
        ]));
        assert_eq!(r["content"][0], json!({"type":"text","text":"hi"}));
        assert_eq!(
            r["content"][1],
            json!({"type":"image","data":"AA==","mimeType":"image/png"})
        );
        assert_eq!(r["isError"], false);
        let e = tool_result(&Reply::Err("boom".into()));
        assert_eq!(e["isError"], true);
        assert_eq!(e["content"][0]["text"], "boom");
    }

    #[test]
    fn no_reply_warns_the_action_may_have_run() {
        let r = no_reply_result(200);
        assert_eq!(r["isError"], true);
        let t = r["content"][0]["text"].as_str().unwrap();
        assert!(t.contains("200 s") && t.contains("pode ter sido executada") && !t.contains("não está aberto"));
    }

    #[test]
    fn bridge_timeout_covers_the_longest_call() {
        // confirmation wait + page load + cursor/settle margins
        assert!(BRIDGE_TIMEOUT_SECS >= 120 + 30 + 10);
    }

    #[test]
    fn bridge_reports_closed_app() {
        let r = closed_app_result();
        assert_eq!(r["isError"], true);
        assert!(
            r["content"][0]["text"]
                .as_str()
                .unwrap()
                .contains("Cesar não está aberto")
        );
    }
}
