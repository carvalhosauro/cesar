//! `cesar-mcp`: MCP server on stdio that forwards tool calls to the running Cesar over
//! its Unix socket. Add it to an agent with e.g. `claude mcp add cesar -- cesar-mcp`.

use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::time::Duration;

use cesar::agent::auth::{agent_paths, check_private, read_token, runtime_dir};
use cesar::agent::mcp::{
    BRIDGE_TIMEOUT_SECS, Step, call_response, closed_app_result, handle_message, no_reply_result, tool_result,
};
use cesar::agent::protocol::{ReplyLine, Request, encode_line};
use serde_json::Value;

/// Sends one call to Cesar. "Not open" only when it cannot be reached at all; once the
/// request is sent, a missing answer says the action may have run.
fn forward(id: u64, tool: &str, args: Value) -> Value {
    let paths = agent_paths(&runtime_dir(), cesar::instance::name().as_deref());
    // A token or socket another user could have planted is never trusted.
    if check_private(&paths).is_err() {
        return closed_app_result();
    }
    let (Ok(token), Ok(mut stream)) = (read_token(&paths), UnixStream::connect(&paths.socket)) else {
        return closed_app_result();
    };
    let request = Request {
        id,
        token,
        tool: tool.to_string(),
        args,
    };
    if stream
        .set_read_timeout(Some(Duration::from_secs(BRIDGE_TIMEOUT_SECS)))
        .is_err()
        || stream.write_all(encode_line(&request).as_bytes()).is_err()
    {
        return closed_app_result();
    }
    let mut line = String::new();
    match BufReader::new(stream).read_line(&mut line) {
        Ok(n) if n > 0 => match serde_json::from_str::<ReplyLine>(line.trim_end()) {
            Ok(reply) if reply.id == id => tool_result(&reply.reply),
            _ => no_reply_result(BRIDGE_TIMEOUT_SECS),
        },
        _ => no_reply_result(BRIDGE_TIMEOUT_SECS),
    }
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
                call_response(id, forward(next_id, &call_name, args))
            }
        };
        if writeln!(stdout, "{out}").and_then(|()| stdout.flush()).is_err() {
            break;
        }
    }
}
