use std::io;
use std::path::PathBuf;

use dm_mcp::{McpServer, PathPolicy};

fn parse_cli_options() -> (Option<PathBuf>, Option<bool>) {
    let mut root = None;
    let mut auto_save = None;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        if arg == "--root" {
            root = args.next().map(PathBuf::from);
        } else if let Some(rest) = arg.strip_prefix("--root=") {
            root = Some(PathBuf::from(rest));
        } else if arg == "--auto-save" {
            auto_save = Some(true);
        } else if arg == "--no-auto-save" {
            auto_save = Some(false);
        }
    }
    if root.is_none() {
        root = std::env::var_os("MOSYN_MCP_ROOT").map(PathBuf::from);
    }
    (root, auto_save)
}

fn main() {
    let (root_opt, auto_save_opt) = parse_cli_options();
    let policy = match root_opt {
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
    if let Some(enabled) = auto_save_opt {
        server.set_auto_save(enabled);
    }
    eprintln!(
        "[mosyn-mcp] ready (v{}, stdio JSON-RPC 2.0, auto_save={})",
        env!("CARGO_PKG_VERSION"),
        server.auto_save()
    );

    let stdin = io::stdin();
    let stdout = io::stdout();
    if let Err(e) = server.serve_stdio(stdin.lock(), stdout.lock()) {
        eprintln!("[mosyn-mcp] I/O error: {e}");
        std::process::exit(1);
    }
}
