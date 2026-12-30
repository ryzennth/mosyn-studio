//! Mosyn Studio MCP Server (`MosynMCP`): JSON-RPC 2.0 over `stdio` wrapping
//! `dm-core`, `dm-storage`, `dm-render`, and `dm-media`.

pub mod error;
pub mod protocol;
pub mod security;
pub mod server;

pub use error::McpError;
pub use protocol::tool_definitions;
pub use security::PathPolicy;
pub use server::{McpServer, MCP_PROTOCOL_VERSION};
