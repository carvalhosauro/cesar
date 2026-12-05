//! One JSON line per request and per reply between `cesar-mcp` and the Cesar socket.

use serde::{Deserialize, Serialize};

/// `cesar-mcp` → Cesar.
#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct Request {
    pub id: u64,
    pub token: String,
    pub tool: String,
    #[serde(default)]
    pub args: serde_json::Value,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum Content {
    Text { text: String },
    Image { png_base64: String },
}

impl Content {
    pub fn text(t: impl Into<String>) -> Content {
        Content::Text { text: t.into() }
    }
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub enum Reply {
    #[serde(rename = "ok")]
    Ok(Vec<Content>),
    #[serde(rename = "error")]
    Err(String),
}

/// Cesar → `cesar-mcp`: `{"id":1,"ok":[…]}` or `{"id":1,"error":"…"}`.
#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct ReplyLine {
    pub id: u64,
    #[serde(flatten)]
    pub reply: Reply,
}

/// JSON on one line, newline-terminated.
#[expect(
    clippy::expect_used,
    reason = "protocol types have string keys only; serialization cannot fail"
)]
pub fn encode_line<T: Serialize>(v: &T) -> String {
    let mut s = serde_json::to_string(v).expect("serializable");
    s.push('\n');
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn roundtrip_request_line() {
        let r = Request {
            id: 7,
            token: "t".into(),
            tool: "click".into(),
            args: json!({"ref": 3}),
        };
        let line = encode_line(&r);
        assert!(line.ends_with('\n') && !line[..line.len() - 1].contains('\n'));
        let back: Request = serde_json::from_str(line.trim_end()).unwrap();
        assert_eq!(back.id, 7);
        assert_eq!(back.args["ref"], 3);
    }

    #[test]
    fn reply_serialization() {
        let ok = ReplyLine {
            id: 1,
            reply: Reply::Ok(vec![Content::Text { text: "x".into() }]),
        };
        assert_eq!(
            serde_json::to_value(&ok).unwrap(),
            json!({"id":1,"ok":[{"type":"text","text":"x"}]})
        );
        let err = ReplyLine {
            id: 1,
            reply: Reply::Err("e".into()),
        };
        assert_eq!(serde_json::to_value(&err).unwrap(), json!({"id":1,"error":"e"}));
        let img = ReplyLine {
            id: 2,
            reply: Reply::Ok(vec![Content::Image {
                png_base64: "AA==".into(),
            }]),
        };
        let v = serde_json::to_value(&img).unwrap();
        assert_eq!(v, json!({"id":2,"ok":[{"type":"image","png_base64":"AA=="}]}));
        let back: ReplyLine = serde_json::from_value(v).unwrap();
        assert!(matches!(back.reply, Reply::Ok(ref c) if c.len() == 1));
    }
}
