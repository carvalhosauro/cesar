//! Agent (MCP) support: the wire protocol between `cesar-mcp` and the app, the tool
//! catalogue, the socket token and helpers shared by both sides.

pub mod auth;
pub mod base64;
pub mod mcp;
pub mod protocol;
pub mod tools;
