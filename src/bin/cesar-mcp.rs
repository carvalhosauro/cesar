//! `cesar-mcp`: MCP server on stdio that forwards tool calls to the running Cesar over
//! its Unix socket. Add it to an agent with e.g. `claude mcp add cesar -- cesar-mcp`.

use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::time::Duration;

use cesar::agent::auth::{agent_paths, read_token};
use cesar::agent::mcp::{Step, call_response, closed_app_result, handle_message, tool_result};
use cesar::agent::protocol::{ReplyLine, Request, encode_line};
use serde_json::Value;

/// Longer than the app's 120 s confirmation wait.
const CALL_TIMEOUT: Duration = Duration::from_secs(150);

fn runtime_dir() -> PathBuf {
    std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
}

/// Sends one call to Cesar; `None` when the app is not reachable.
fn forward(id: u64, tool: &str, args: Value) -> Option<Value> {
    let paths = agent_paths(&runtime_dir());
    let token = read_token(&paths).ok()?;
    let mut stream = UnixStream::connect(&paths.socket).ok()?;
    stream.set_read_timeout(Some(CALL_TIMEOUT)).ok()?;
    let request = Request {
        id,
        token,
        tool: tool.to_string(),
        args,
    };
    stream.write_all(encode_line(&request).as_bytes()).ok()?;
    let mut line = String::new();
    BufReader::new(stream).read_line(&mut line).ok()?;
    let reply: ReplyLine = serde_json::from_str(line.trim_end()).ok()?;
    Some(tool_result(&reply.reply))
}

fn main() {
    let stdin = std::io::stdin();
    let mut stdout = std::io::stdout();
    let mut next_id = 1u64;
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        if line.trim().is_empty() {
            continue;
        }
        let out = match handle_message(&line) {
            Step::Ignore => continue,
            Step::Reply(v) => v,
            Step::Forward { id, call_name, args } => {
                next_id += 1;
                let result = forward(next_id, &call_name, args).unwrap_or_else(closed_app_result);
                call_response(id, result)
            }
        };
        if writeln!(stdout, "{out}").and_then(|_| stdout.flush()).is_err() {
            break;
        }
    }
}
