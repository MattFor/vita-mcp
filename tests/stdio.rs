//! The `vita-mcp` binary over stdio, as an MCP client starts it: straight to the console, through the daemon, and with a
//! real console.

#![allow(clippy::unwrap_used)]

mod common;

use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use common::{Client, call, ok, text};
use rmcp::ServiceExt;
use rmcp::transport::TokioChildProcess;
use serde_json::json;
use tempfile::TempDir;

const BIN: &str = env!("CARGO_BIN_EXE_vita-mcp");

/// The binary with a simulated console, and a home folder without a daemon: no test reaches a real console.
fn simulated(home: &TempDir) -> Command {
	let mut c = Command::new(BIN);
	c.env("VITAD_SIM", "1");
	for name in [
		"HOME",
		// The home folder on Windows.
		"USERPROFILE",
		"XDG_RUNTIME_DIR",
		"XDG_CONFIG_HOME",
		"XDG_STATE_HOME",
		"XDG_CACHE_HOME",
		"TMPDIR",
	] {
		c.env(name, home.path());
	}
	c
}

async fn connect(command: Command) -> Client {
	let child = TokioChildProcess::new(tokio::process::Command::from(command)).unwrap();
	().serve(child).await.unwrap()
}

#[test]
fn command_line() {
	let run = |arg: &str| Command::new(BIN).arg(arg).output().unwrap();
	let out = run("--version");
	assert!(out.status.success());
	assert_eq!(
		String::from_utf8_lossy(&out.stdout).trim(),
		format!("vita-mcp {}", env!("CARGO_PKG_VERSION"))
	);
	let out = run("--help");
	assert!(out.status.success() && String::from_utf8_lossy(&out.stdout).contains("claude mcp add"));
	assert_eq!(run("--bogus").status.code(), Some(2));
}

#[tokio::test]
async fn serves_over_stdio() {
	let home = tempfile::tempdir().unwrap();
	let client = connect(simulated(&home)).await;
	let info = client.peer_info().unwrap();
	assert_eq!(info.server_info.as_ref().map(|s| s.name.as_str()), Some("vita-mcp"));
	assert_eq!(client.list_all_tools().await.unwrap().len(), 14);
	let s = ok(&client, "status", json!({})).await;
	assert_eq!(s["address"], "/dev/ttySIM0", "{s}");

	let file = home.path().join("notes.txt");
	std::fs::write(&file, b"hello").unwrap();
	ok(
		&client,
		"upload_file",
		json!({ "local_path": file, "path": "ux0:data" }),
	)
	.await;
	let r = ok(&client, "read_file", json!({ "path": "ux0:data/notes.txt" })).await;
	assert_eq!(r["text"], "hello");

	// Hidden folders of the home folder, in both directions.
	let hidden = home.path().join(".ssh");
	std::fs::create_dir(&hidden).unwrap();
	std::fs::write(hidden.join("id"), b"secret").unwrap();
	for (tool, path, local) in [
		("download_file", "ux0:data/notes.txt", hidden.join("authorized_keys")),
		("download_file", "ux0:data/notes.txt", home.path().join(".profile")),
		("upload_file", "ux0:data", hidden.join("id")),
	] {
		let r = call(&client, tool, json!({ "path": path, "local_path": local })).await;
		assert!(
			r.is_error == Some(true) && text(&r).contains("hidden folder"),
			"{}",
			text(&r)
		);
	}
	assert!(!hidden.join("authorized_keys").exists());
	client.cancel().await.unwrap();
}

/// The binary ends some seconds after its client, also in the middle of a call.
#[test]
fn ends_with_its_client() {
	use std::io::Write;
	let home = tempfile::tempdir().unwrap();
	let mut child = simulated(&home)
		.stdin(Stdio::piped())
		.stdout(Stdio::null())
		.spawn()
		.unwrap();
	let mut stdin = child.stdin.take().unwrap();
	let steps = vec![json!({ "wait_ms": 9000 }); 3];
	for line in [
		json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
			"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": { "name": "x", "version": "0" } } }),
		json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }),
		json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/call",
			"params": { "name": "input", "arguments": { "steps": steps } } }),
	] {
		writeln!(stdin, "{line}").unwrap();
	}
	std::thread::sleep(Duration::from_millis(300));
	assert!(child.try_wait().unwrap().is_none(), "it runs");
	drop(stdin);
	// rmcp gives a running call 5 s to answer.
	let end = Instant::now() + Duration::from_secs(10);
	while child.try_wait().unwrap().is_none() {
		if Instant::now() > end {
			child.kill().unwrap();
			panic!("it still runs");
		}
		std::thread::sleep(Duration::from_millis(10));
	}
}

/// The same tools through the real daemon, which owns the console.
#[cfg(unix)]
#[tokio::test]
async fn works_through_the_daemon() {
	use vita_link::sim::State;
	use vitad::daemon::{Config, Daemon};
	use vitad::sim::Sim;

	let home = tempfile::tempdir().unwrap();
	let (sim, state) = (Sim::default(), State::new());
	// With a pace, `wait` commands take their time.
	sim.plug("/dev/ttySIM0", &state, Duration::from_millis(1));
	// The folder that `VITAD_SIM=1` makes a client look in.
	let _daemon = Daemon::start(Config::new(home.path().join("vitad-sim")), Box::new(sim.clone())).unwrap();
	// If it went around the daemon it would get another simulated console, not `state`.
	let client = connect(simulated(&home)).await;

	let file = home.path().join("notes.txt");
	std::fs::write(&file, vec![b'x'; 300_000]).unwrap();
	ok(
		&client,
		"upload_file",
		json!({ "local_path": file, "path": "ux0:data" }),
	)
	.await;
	assert_eq!(state.lock().read("ux0:data/notes.txt").map(<[u8]>::len), Ok(300_000));
	let r = call(&client, "delete_file", json!({ "path": "ur0:tai/config.txt" })).await;
	assert!(text(&r).contains("Refused"), "{}", text(&r));

	// The server dies in the middle of its input: the daemon lets go of everything.
	state.lock().commands.clear();
	let params = rmcp::model::CallToolRequestParams::new("input").with_arguments(
		json!({ "steps": vec![json!({ "buttons": ["cross"], "hold_ms": 150 }); 20] })
			.as_object()
			.unwrap()
			.clone(),
	);
	let playing = tokio::time::timeout(Duration::from_millis(400), client.call_tool(params));
	assert!(playing.await.is_err(), "it was still playing");
	client.cancel().await.unwrap();
	let end = Instant::now() + Duration::from_secs(5);
	while !common::held(&state.lock().commands).is_empty() {
		assert!(Instant::now() < end, "{:?}", state.lock().commands);
		tokio::time::sleep(Duration::from_millis(10)).await;
	}
	let sent = state.lock().commands.len();
	assert!((1..20).contains(&sent), "{sent}");

	let client = connect(simulated(&home)).await;
	sim.unplug("/dev/ttySIM0");
	tokio::time::sleep(Duration::from_millis(50)).await;
	let s = ok(&client, "status", json!({})).await;
	assert!(s["problem"].as_str().is_some_and(|p| p.contains("vita doctor")), "{s}");
	client.cancel().await.unwrap();
}

/// A short session with the real console: `VITA_HW=1 cargo test --test stdio -- --ignored`, or its address for Wi-Fi. It
/// changes only files in `ux0:data/vita-mcp-test`, and leaves one screenshot in the console's gallery.
#[tokio::test]
#[ignore = "needs a real console: VITA_HW=1, or its address"]
async fn hardware_session() {
	let Ok(target) = std::env::var("VITA_HW") else {
		eprintln!("skipped: set VITA_HW=1");
		return;
	};
	let at = |mut arguments: serde_json::Value| {
		if target != "1" {
			arguments["target"] = json!(target);
		}
		arguments
	};
	const DIR: &str = "ux0:data/vita-mcp-test";
	let client = connect(Command::new(BIN)).await;
	let s = ok(&client, "status", at(json!({}))).await;
	assert_eq!(s["connected"], true, "{s}");
	eprintln!("{s}");
	eprintln!("{}", ok(&client, "list_files", at(json!({ "path": "ux0:app" }))).await);

	let r = call(&client, "screenshot", at(json!({}))).await;
	assert!(
		r.content.iter().any(|c| c.as_image().is_some()),
		"no picture: {:?}",
		r.content
	);

	let dir = tempfile::tempdir().unwrap();
	let data: Vec<u8> = (0..200_000_u32).map(|n| b'a' + (n % 26) as u8).collect();
	std::fs::write(dir.path().join("test.txt"), &data).unwrap();
	let path = format!("{DIR}/test.txt");
	let upload = json!({ "local_path": dir.path().join("test.txt"), "path": path, "overwrite": true });
	ok(&client, "upload_file", at(upload)).await;
	let r = ok(&client, "read_log", at(json!({ "path": path, "max_bytes": 26 }))).await;
	assert_eq!(r["next_offset"], 200_000, "{r}");
	let copy = dir.path().join("copy.txt");
	ok(
		&client,
		"download_file",
		at(json!({ "path": path, "local_path": copy })),
	)
	.await;
	assert!(std::fs::read(copy).unwrap() == data);
	for path in [&path, DIR] {
		ok(&client, "delete_file", at(json!({ "path": path }))).await;
	}

	// A finger on the back, which the home screen ignores.
	let steps = json!([{ "touch": [{ "panel": "rear", "x": 480, "y": 272 }] }]);
	ok(&client, "input", at(json!({ "steps": steps }))).await;
	eprintln!("{}", ok(&client, "crash_report", at(json!({}))).await);
	client.cancel().await.unwrap();
}
