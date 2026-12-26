//! `vita-mcp`: the MCP server on stdio, for MCP clients to start.

use std::process::ExitCode;

use rmcp::ServiceExt;
use vita_mcp::{VitaServer, Vitad};

const USAGE: &str = "vita-mcp: MCP server for PlayStation Vita consoles, spoken over stdin/stdout.
Add it to an MCP client (for Claude Code: claude mcp add vita -- vita-mcp); it takes no arguments.";

#[tokio::main(flavor = "current_thread")]
async fn main() -> ExitCode {
	match std::env::args().nth(1).as_deref() {
		None => {}
		Some("--version" | "-V") => {
			println!("vita-mcp {}", env!("CARGO_PKG_VERSION"));
			return ExitCode::SUCCESS;
		}
		Some("--help" | "-h") => {
			println!("{USAGE}");
			return ExitCode::SUCCESS;
		}
		Some(other) => {
			eprintln!("vita-mcp: unexpected argument {other:?}\n{USAGE}");
			return ExitCode::from(2);
		}
	}
	let served = match VitaServer::new(Vitad).serve(rmcp::transport::stdio()).await {
		Ok(service) => service.waiting().await.map(drop).map_err(|e| e.to_string()),
		Err(e) => Err(e.to_string()),
	};
	match served {
		Ok(()) => ExitCode::SUCCESS,
		Err(e) => {
			eprintln!("vita-mcp: {e}");
			ExitCode::FAILURE
		}
	}
}
