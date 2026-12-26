//! A simulated console behind the real server, and clients that talk to it over an in-memory transport.

#![allow(dead_code, missing_docs, clippy::unwrap_used)]

pub mod fixtures;

use std::io::{Read, Write};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use rmcp::ServiceExt;
use rmcp::model::{CallToolRequestParams, CallToolResult};
use rmcp::service::{RoleClient, RunningService};
use serde_json::{Value, json};
use vita_link::sim::{Memory, State};
use vita_link::{Cancel, Device, Entry, Error, Link, Result, Transport, Vita};
use vita_mcp::{Backend, Limits, VitaServer};

/// The only console on the simulated USB.
pub const PORT: &str = "/dev/ttySIM0";
const CHUNK: usize = 64 << 10;

/// A console that can be slow, silent or unplugged. Clones share it.
#[derive(Clone, Default)]
pub struct Sim {
	pub state: State,
	pub faults: Arc<Faults>,
}

#[derive(Default)]
pub struct Faults {
	/// No console at all.
	pub unplugged: AtomicBool,
	/// The cable is pulled after this many operations; 0 is never.
	pub pull_after: AtomicU32,
	/// Requests are never answered; a cancel ends them.
	pub silent: AtomicBool,
	/// Requests are never answered, and a cancel does not end them.
	pub deaf: AtomicBool,
	/// Time for each 64 KiB of a file.
	pub pace_ms: AtomicU64,
	/// The answer to the next press or installation is lost.
	pub lose_answer: AtomicBool,
	/// `wait` commands take their time.
	pub real_time: AtomicBool,
	/// How long an installation takes on the console.
	pub promote_ms: AtomicU64,
	/// Another program has the console at the first look after an installation.
	pub busy_after_promote: AtomicBool,
	busy: AtomicBool,
	/// What the console saves as its next screenshots, instead of a good picture.
	pub picture: Mutex<Option<Vec<u8>>>,
	/// Runs when the console is opened.
	pub on_connect: Mutex<Option<Box<dyn Fn() + Send>>>,
	/// Operations so far.
	pub operations: AtomicU32,
}

impl Backend for Sim {
	fn connect(&self, target: Option<&str>) -> Result<Box<dyn Vita>> {
		if let Some(run) = &*self.faults.on_connect.lock().unwrap() {
			run();
		}
		if self.faults.unplugged.load(Ordering::SeqCst) || target.is_some_and(|t| t != PORT) {
			return Err(Error::Disconnected("no console on USB".into()));
		}
		Ok(Box::new(Device::new(Cable {
			memory: Memory::new(self.state.clone()),
			state: self.state.clone(),
			faults: Arc::clone(&self.faults),
			cancel: None,
		})))
	}
}

struct Cable {
	memory: Memory,
	state: State,
	faults: Arc<Faults>,
	cancel: Option<Cancel>,
}

impl Cable {
	fn cancelled(&self) -> Result<()> {
		if self.cancel.as_ref().is_some_and(|c| c()) {
			return Err(Error::Cancelled);
		}
		Ok(())
	}

	/// Begin an operation.
	fn step(&self) -> Result<()> {
		let f = &self.faults;
		let count = f.operations.fetch_add(1, Ordering::SeqCst) + 1;
		let pull = f.pull_after.load(Ordering::SeqCst);
		if pull > 0 && count > pull {
			f.unplugged.store(true, Ordering::SeqCst);
		}
		while f.silent.load(Ordering::SeqCst) || f.deaf.load(Ordering::SeqCst) {
			if !f.deaf.load(Ordering::SeqCst) {
				self.cancelled()?;
			}
			std::thread::sleep(Duration::from_millis(2));
		}
		if f.unplugged.load(Ordering::SeqCst) {
			return Err(Error::Disconnected("the cable was pulled".into()));
		}
		self.cancelled()
	}

	/// The simulated console saves a file that is no picture.
	fn save_picture(&self) {
		const FOLDER: &str = "ux0:picture/SCREENSHOT";
		let mut c = self.state.lock();
		let newest = c
			.list(FOLDER)
			.unwrap()
			.iter()
			.max_by_key(|n| n.modified)
			.unwrap()
			.path
			.clone();
		let picture = self.faults.picture.lock().unwrap().clone();
		c.write(&newest, picture.unwrap_or_else(|| fixtures::PNG.to_vec()))
			.unwrap();
	}

	fn pace(&self) -> Result<()> {
		std::thread::sleep(Duration::from_millis(self.faults.pace_ms.load(Ordering::SeqCst)));
		self.cancelled()
	}
}

impl Transport for Cable {
	fn link(&self) -> Link {
		Link::Usb
	}

	fn address(&self) -> String {
		PORT.into()
	}

	fn max_command(&self) -> usize {
		self.memory.max_command()
	}

	fn list(&mut self, path: &str) -> Result<Vec<Entry>> {
		self.step()?;
		self.memory.list(path)
	}

	fn stat(&mut self, path: &str) -> Result<Entry> {
		self.step()?;
		if self.faults.busy.swap(false, Ordering::SeqCst) {
			return Err(Error::Busy("another program uses it".into()));
		}
		self.memory.stat(path)
	}

	fn get(&mut self, path: &str, offset: u64, len: u64, sink: &mut dyn Write) -> Result<u64> {
		self.step()?;
		for _ in 0..=len / CHUNK as u64 {
			self.pace()?;
		}
		self.memory.get(path, offset, len, sink)
	}

	fn put(&mut self, path: &str, size: u64, source: &mut dyn Read, sent: &mut dyn FnMut(u64)) -> Result<()> {
		self.step()?;
		let mut data = Vec::new();
		while (data.len() as u64) < size {
			self.pace()?;
			source.take(CHUNK as u64).read_to_end(&mut data)?;
			sent(data.len() as u64);
		}
		self.memory.put(path, size, &mut &data[..], &mut |_| {})
	}

	fn mkdir(&mut self, path: &str) -> Result<()> {
		self.step()?;
		self.memory.mkdir(path)
	}

	fn remove(&mut self, path: &str) -> Result<()> {
		self.step()?;
		self.memory.remove(path)
	}

	fn rename(&mut self, from: &str, to: &str) -> Result<()> {
		self.step()?;
		self.memory.rename(from, to)
	}

	/// As on a real console, nothing ends a chain that runs.
	fn command(&mut self, line: &str, wait: Duration) -> Result<String> {
		self.step()?;
		let reply = self.memory.command(line, wait);
		if line == "screenshot" {
			self.save_picture();
		}
		if line.starts_with("promote") && self.faults.busy_after_promote.load(Ordering::SeqCst) {
			self.faults.busy.store(true, Ordering::SeqCst);
		}
		let does = line.starts_with("press") || line.starts_with("promote");
		if does && self.faults.lose_answer.swap(false, Ordering::SeqCst) {
			return Err(Error::Timeout("no answer".into()));
		}
		if line.starts_with("promote") {
			std::thread::sleep(Duration::from_millis(self.faults.promote_ms.load(Ordering::SeqCst)));
		} else if self.faults.real_time.load(Ordering::SeqCst) {
			std::thread::sleep(wait);
		}
		reply
	}

	fn set_cancel(&mut self, cancel: Option<Cancel>) {
		self.cancel.clone_from(&cancel);
		self.memory.set_cancel(cancel);
	}
}

impl Sim {
	/// Add a file and the folders it is in.
	pub fn add(&self, path: &str, data: impl Into<Vec<u8>>) {
		let mut c = self.state.lock();
		for (at, _) in path.match_indices('/') {
			let _ = c.mkdir(&path[..at]);
		}
		c.write(path, data.into()).unwrap();
	}

	pub fn read(&self, path: &str) -> Option<Vec<u8>> {
		self.state.lock().read(path).ok().map(<[u8]>::to_vec)
	}

	/// The names in a folder.
	pub fn names(&self, path: &str) -> Vec<String> {
		let c = self.state.lock();
		let name = |n: &&vita_link::sim::Node| n.path.rsplit(['/', ':']).next().unwrap().to_owned();
		c.list(path).unwrap().iter().map(name).collect()
	}

	/// The command lines the console got since the last look.
	pub fn commands(&self) -> Vec<String> {
		std::mem::take(&mut self.state.lock().commands)
	}

	/// The command lines that change something on the console.
	pub fn changes(&self) -> Vec<String> {
		let mut lines = self.commands();
		lines.retain(|l| l != "version" && l != "help");
		lines
	}

	/// Wait until the console got a request.
	pub async fn reached(&self, operations: u32) {
		let end = Instant::now() + Duration::from_secs(5);
		while self.faults.operations.load(Ordering::SeqCst) < operations {
			assert!(Instant::now() < end, "no request reached the console");
			tokio::time::sleep(Duration::from_millis(2)).await;
		}
	}
}

/// The inputs that `lines` leave held down.
pub fn held(lines: &[String]) -> Vec<String> {
	let mut held: Vec<String> = Vec::new();
	for command in lines.iter().flat_map(|l| l.split(';')) {
		let words: Vec<_> = command.split_whitespace().collect();
		let input = |n: usize| words[1..words.len().min(n)].join(" ");
		match words[..] {
			["press", what, ..] => held.push(input(if what.ends_with("touch") { 3 } else { 2 })),
			["release", "all"] => held.clear(),
			["release", ..] => {
				let released = input(3);
				held.retain(|h| *h != released);
			}
			_ => {}
		}
	}
	held
}

pub type Client = RunningService<RoleClient, ()>;

fn serve(sim: &Sim, limits: Limits) -> tokio::io::DuplexStream {
	let (server_io, client_io) = tokio::io::duplex(1 << 20);
	let server = VitaServer::new(sim.clone()).with_limits(limits);
	tokio::spawn(async move {
		if let Ok(running) = server.serve(server_io).await {
			let _ = running.waiting().await;
		}
	});
	client_io
}

/// The server over `sim`, and a client connected to it.
pub async fn start(sim: &Sim) -> Client {
	start_with(sim, Limits::default()).await
}

/// [`start`] with other limits.
pub async fn start_with(sim: &Sim, limits: Limits) -> Client {
	().serve(serve(sim, limits)).await.expect("client connects")
}

pub async fn call(client: &Client, tool: &str, args: Value) -> CallToolResult {
	let mut params = CallToolRequestParams::new(tool.to_owned());
	if let Value::Object(m) = args {
		params = params.with_arguments(m);
	}
	client.call_tool(params).await.expect("the call reaches the server")
}

pub fn text(r: &CallToolResult) -> String {
	r.content
		.iter()
		.filter_map(|c| c.as_text().map(|t| t.text.clone()))
		.collect::<Vec<_>>()
		.join("\n")
}

/// The structured result of a successful call.
pub async fn ok(client: &Client, tool: &str, args: Value) -> Value {
	let r = call(client, tool, args.clone()).await;
	assert_ne!(r.is_error, Some(true), "{tool} {args} failed: {}", text(&r));
	r.structured_content.clone().unwrap_or(Value::Null)
}

/// The message of a failed call.
pub async fn err(client: &Client, tool: &str, args: Value) -> String {
	let r = call(client, tool, args.clone()).await;
	assert_eq!(
		r.is_error,
		Some(true),
		"{tool} {args} should fail, got {:?}",
		r.structured_content
	);
	text(&r)
}

/// Write a local file and return its path.
pub fn local(dir: &Path, name: &str, data: &[u8]) -> String {
	let path = dir.join(name);
	std::fs::write(&path, data).unwrap();
	path.to_str().unwrap().to_owned()
}

/// A client that writes JSON-RPC by hand: for old and new protocol versions, and for calls with and without a progress
/// token.
pub struct Raw {
	lines: tokio::io::Lines<tokio::io::BufReader<tokio::io::ReadHalf<tokio::io::DuplexStream>>>,
	out: tokio::io::WriteHalf<tokio::io::DuplexStream>,
	next: u64,
}

impl Raw {
	/// The server over `sim`, not initialised.
	pub fn connect(sim: &Sim, limits: Limits) -> Raw {
		use tokio::io::AsyncBufReadExt;
		let (r, out) = tokio::io::split(serve(sim, limits));
		Raw {
			lines: tokio::io::BufReader::new(r).lines(),
			out,
			next: 1,
		}
	}

	/// The handshake of the protocols before 2026-07-28; returns the server's answer.
	pub async fn initialise(&mut self, version: &str) -> Value {
		let init = json!({
			"protocolVersion": version,
			"capabilities": {},
			"clientInfo": { "name": "raw", "version": "0" },
		});
		let (_, answer) = self.request("initialize", init).await;
		self.send(json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }))
			.await;
		answer
	}

	pub async fn send(&mut self, v: Value) {
		use tokio::io::AsyncWriteExt;
		let mut line = v.to_string();
		line.push('\n');
		self.out.write_all(line.as_bytes()).await.expect("sent");
	}

	/// Send a request and return its ID.
	pub async fn ask(&mut self, method: &str, params: Value) -> u64 {
		let id = self.next;
		self.next += 1;
		self.send(json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }))
			.await;
		id
	}

	/// The notifications that come before the answer to `id`, and the answer.
	pub async fn answer(&mut self, id: u64) -> (Vec<Value>, Value) {
		let mut notes = Vec::new();
		loop {
			let line = self.lines.next_line().await.expect("readable").expect("an answer");
			let v: Value = serde_json::from_str(&line).expect("JSON");
			if v["id"] == id {
				return (notes, v);
			}
			notes.push(v);
		}
	}

	pub async fn request(&mut self, method: &str, params: Value) -> (Vec<Value>, Value) {
		let id = self.ask(method, params).await;
		self.answer(id).await
	}

	/// The result of a tool.
	pub async fn call(&mut self, tool: &str, args: Value) -> Value {
		let (_, mut answer) = self
			.request("tools/call", json!({ "name": tool, "arguments": args }))
			.await;
		answer["result"].take()
	}

	pub async fn cancel(&mut self, id: u64) {
		self.send(json!({ "jsonrpc": "2.0", "method": "notifications/cancelled", "params": { "requestId": id } }))
			.await;
	}
}
