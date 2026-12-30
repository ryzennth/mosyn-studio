use std::io;
use std::path::PathBuf;

use dm_mcp::{McpServer, PathPolicy};

fn parse_root_arg() -> Option<PathBuf> {
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        if arg == "--root" {
            return args.next().map(PathBuf::from);
        }
        if let Some(rest) = arg.strip_prefix("--root=") {
            return Some(PathBuf::from(rest));
        }
    }
    std::env::var_os("MOSYN_MCP_ROOT").map(PathBuf::from)
}

fn main() {
    let policy = match parse_root_arg() {
        Some(root) => match PathPolicy::confined_to(&root) {
            Ok(p) => {
                eprintln!("[mosyn-mcp] confined to root: {}", root.display());
                p
            }
            Err(e) => {
                eprintln!("[mosyn-mcp] fatal: {e}");
                std::process::exit(1);
            }
        },
        None => {
            eprintln!("[mosyn-mcp] running without root restriction (pass --root <dir> to confine file access)");
            PathPolicy::unrestricted()
        }
    };

    let mut server = McpServer::new(policy);
    eprintln!(
        "[mosyn-mcp] ready (v{}, stdio JSON-RPC 2.0)",
        env!("CARGO_PKG_VERSION")
    );

    let stdin = io::stdin();
    let stdout = io::stdout();
    if let Err(e) = server.serve_stdio(stdin.lock(), stdout.lock()) {
        eprintln!("[mosyn-mcp] I/O error: {e}");
        std::process::exit(1);
    }
}
