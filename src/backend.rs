//! Where consoles come from.

use vita_link::{Result, Vita};

/// A source of consoles. The server opens one per tool call and closes it afterwards, so the console stays free for the
/// daemon, the mounted drive and other programs between calls.
pub trait Backend: Send + Sync + 'static {
	/// Open the console at `target` (a serial device, or a private IPv4 address for Wi-Fi), or the only one on USB.
	fn connect(&self, target: Option<&str>) -> Result<Box<dyn Vita>>;
}

/// Real consoles: through the `vitad` daemon when it runs (shared with the drive and other programs), otherwise directly.
#[derive(Clone, Copy, Debug, Default)]
pub struct Vitad;

impl Backend for Vitad {
	fn connect(&self, target: Option<&str>) -> Result<Box<dyn Vita>> {
		vitad::connect(target)
	}
}
