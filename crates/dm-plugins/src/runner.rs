//! Host runner for standardized `SidecarTool` plugins speaking **Mosyn Plugin Protocol v1**
//! (newline-delimited JSON-RPC 2.0 over `stdio`).

use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::Stdio;

use dm_media::hidden_command;
use dm_storage::sanitize_relative_path;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::error::PluginError;
use crate::manifest::{PluginKind, PluginManifest, PLUGIN_API_VERSION};

/// Metadata returned by a sidecar plugin for `plugin/info`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginInfoResponse {
    pub id: String,
    pub name: String,
    pub version: String,
    pub api_version: u32,
    #[serde(default)]
    pub commands: Vec<String>,
}

/// Request payload sent to a sidecar plugin via `plugin/run`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PluginRunRequest {
    pub command: String,
    #[serde(default)]
    pub options: Value,
    #[serde(default)]
    pub media_path: Option<String>,
    #[serde(default)]
    pub scene_summary: Option<Value>,
}

/// Structured result returned by a sidecar plugin from `plugin/run`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginRunResponse {
    pub status: String,
    #[serde(default)]
    pub message: Option<String>,
    #[serde(default)]
    pub outputs: Value,
}

/// Queries `plugin/info` from an installed `SidecarTool` plugin executable.
pub fn query_sidecar_info(
    install_dir: &Path,
    manifest: &PluginManifest,
) -> Result<PluginInfoResponse, PluginError> {
    let exe = resolve_sidecar_exe(install_dir, manifest)?;
    let resp = call_sidecar_once(&exe, "plugin/info", json!({}))?;
    let info: PluginInfoResponse = serde_json::from_value(resp)?;
    if info.api_version != PLUGIN_API_VERSION {
        return Err(PluginError::UnsupportedApiVersion {
            found: info.api_version,
            expected: PLUGIN_API_VERSION,
        });
    }
    Ok(info)
}

/// Invokes a command on an installed `SidecarTool` plugin using `plugin/run`.
pub fn run_sidecar_command(
    install_dir: &Path,
    manifest: &PluginManifest,
    req: &PluginRunRequest,
) -> Result<PluginRunResponse, PluginError> {
    let exe = resolve_sidecar_exe(install_dir, manifest)?;
    let params = serde_json::to_value(req)?;
    let resp = call_sidecar_once(&exe, "plugin/run", params)?;
    Ok(serde_json::from_value(resp)?)
}

fn resolve_sidecar_exe(install_dir: &Path, manifest: &PluginManifest) -> Result<std::path::PathBuf, PluginError> {
    if manifest.kind != PluginKind::SidecarTool {
        return Err(PluginError::Runtime(format!(
            "plugin '{}' is {:?}, not a sidecar_tool",
            manifest.id, manifest.kind
        )));
    }
    let entry = manifest
        .entry
        .as_deref()
        .ok_or_else(|| PluginError::InvalidManifest("missing sidecar entry".to_string()))?;
    let rel = sanitize_relative_path(entry).map_err(|_| PluginError::UnsafePath(entry.to_string()))?;
    let exe = install_dir.join(rel);
    if !exe.is_file() {
        return Err(PluginError::Runtime(format!(
            "sidecar executable not found: {}",
            exe.display()
        )));
    }
    Ok(exe)
}

fn call_sidecar_once(exe: &Path, method: &str, params: Value) -> Result<Value, PluginError> {
    let exe_str = exe
        .to_str()
        .ok_or_else(|| PluginError::UnsafePath(exe.display().to_string()))?;
    let mut child = hidden_command(exe_str)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| PluginError::Runtime(format!("failed to spawn '{}': {e}", exe.display())))?;

    let payload = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": method,
        "params": params
    });
    let mut line = serde_json::to_string(&payload)?;
    line.push('\n');

    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(line.as_bytes())
            .map_err(|e| PluginError::Runtime(format!("stdin write failed: {e}")))?;
        stdin
            .flush()
            .map_err(|e| PluginError::Runtime(format!("stdin flush failed: {e}")))?;
    }

    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| PluginError::Runtime("missing stdout handle".to_string()))?;
    let mut reader = BufReader::new(stdout);
    let mut response_line = String::new();
    let n = reader
        .read_line(&mut response_line)
        .map_err(|e| PluginError::Runtime(format!("stdout read failed: {e}")))?;
    let _ = child.wait();

    if n == 0 {
        return Err(PluginError::Runtime(format!(
            "plugin '{}' exited without sending a JSON-RPC response",
            exe.display()
        )));
    }
    let parsed: Value = serde_json::from_str(response_line.trim())?;
    if let Some(err) = parsed.get("error") {
        let msg = err
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("unknown plugin error");
        return Err(PluginError::Runtime(msg.to_string()));
    }
    parsed
        .get("result")
        .cloned()
        .ok_or_else(|| PluginError::Runtime("missing 'result' in plugin JSON-RPC response".to_string()))
}
