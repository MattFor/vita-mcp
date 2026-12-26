//! Driver errors as tool errors: what went wrong and what the agent can do about it.

use std::net::Ipv4Addr;
use std::time::Duration;

use vita_link::path::check_change;
use vita_link::{Access, Error, VitaPath};

/// What to check when no console answers, as `vita doctor` does.
const CHECKS: &str = "Ask the user to check, in this order: (1) the console is on and awake; (2) VitaCompanion 1.13 or \
	newer is installed, and the console was restarted since; (3) on USB, the cable carries data and goes to the computer \
	itself, not to a hub, and VitaCompanion's USB mode is on, not that of Content Manager or VitaShell (over Wi-Fi, \
	`vita --target ADDRESS usb auto` turns it on for every start); (4) no other program holds the console; (5) on Wi-Fi, \
	both are in one network and `target` is the console's address (`vita find` shows it). `vita doctor` in a terminal \
	finds the cause.";

/// Why the server stopped a call before it ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stop {
	/// The client cancelled it.
	Cancelled,
	/// The call took this long.
	TooLong(Duration),
}

/// What stopped a call, in one sentence.
pub fn why(s: Stop) -> String {
	match s {
		Stop::Cancelled => "The call was cancelled.".into(),
		Stop::TooLong(t) => format!(
			"The call was stopped after {}, before the client's time limit.",
			secs(t)
		),
	}
}

/// A call the server stopped.
pub fn stopped(s: Stop) -> String {
	let next = match s {
		Stop::Cancelled => "The console is free for the next call.",
		Stop::TooLong(_) => {
			"It may be half done: check with list_files or a screenshot, then retry with less work in one call. If the \
			 console is slow to answer, ask the user whether it is awake."
		}
	};
	format!("{} {next}", why(s))
}

/// A stopped call whose last step has not ended yet.
pub fn left(s: Stop) -> String {
	format!(
		"{} Its last step still runs in the background: the console has not answered its last request, or a large file is \
		 still being checked. The next call can find the server busy. Then check with status what still works.",
		why(s)
	)
}

/// A call that waited too long for the one before it.
pub fn queued(t: Duration) -> String {
	format!(
		"An earlier call still uses the console after {} (calls run one at a time). Retry when it has ended.",
		secs(t)
	)
}

/// "40 s", or "0.3 s" for part of a second.
fn secs(t: Duration) -> String {
	if t.subsec_millis() == 0 {
		format!("{} s", t.as_secs())
	} else {
		format!("{:.1} s", t.as_secs_f64())
	}
}

/// A console operation failed.
pub fn link(e: Error) -> String {
	match e {
		Error::NotFound(p) => format!("No such file or folder on the console: {p}. list_files shows what exists."),
		Error::AlreadyExists(p) => format!(
			"{p} already exists. Pass overwrite: true to replace it (only if the user agrees or you created it), or \
			 choose another path."
		),
		Error::NotEmpty(p) => format!(
			"The folder {p} is not empty. There is no recursive delete: delete its files one by one (list_files shows \
			 them), or ask the user to delete it."
		),
		Error::IsDirectory(p) => format!("{p} is a folder, not a file."),
		Error::NotDirectory(p) => format!("{p} is not a folder, or a part of the path is a file."),
		Error::InvalidPath(m) => {
			format!(
				"Invalid path: {m}. A path on the console is a partition and a path in it, such as ux0:data/notes.txt."
			)
		}
		Error::StorageFull(p) => {
			format!("The console has no space left for {p}. Ask the user what may be deleted.")
		}
		Error::NotAllowed(m) => format!(
			"Refused: {m}. This protects the console, and no argument of this server changes it: do not look for another \
			 way."
		),
		Error::Refused(m) => {
			let meaning = code(&m).map(|c| format!(" {c}.")).unwrap_or_default();
			format!(
				"The console refused: {}.{meaning} It may show a dialog: take a screenshot.",
				m.trim_end_matches('.')
			)
		}
		Error::Unsupported(m) => {
			format!("Not possible with this console: {m}. status shows its version of VitaCompanion.")
		}
		Error::Busy(m) => format!("The console is busy: {m}. Another program uses it; retry in a moment."),
		Error::Damaged(p) => format!("The upload of {p} arrived damaged. The console keeps the old file; retry."),
		Error::Cancelled => stopped(Stop::Cancelled),
		Error::Timeout(m) => format!("The console did not answer: {m}. {CHECKS}"),
		Error::Disconnected(m) => format!("No console: {m}. {CHECKS}"),
		Error::PermissionDenied(m) => format!(
			"No permission to open {m}. On Linux the udev rule 70-ps-vita.rules is missing. Installing it needs root, so \
			 ask the user to do it: `vita doctor` in a terminal shows the commands."
		),
		Error::Io(e) => format!("Reading or writing a file on this computer failed: {e}."),
		e => {
			format!("The console operation failed: {e}. Retry; if it fails again, ask the user to restart the console.")
		}
	}
}

/// What the first `0x8…` code in a message of the console means, if that is known.
fn code(text: &str) -> Option<String> {
	let hex = text.split("0x").nth(1)?.get(..8)?;
	let code = vita_formats::error::describe(vita_formats::error::parse(hex)?)?;
	code.name.map(|_| code.to_string())
}

/// Refuse a console that is not on a cable or in a private network: any other name or address could be a stranger's, and
/// a file would go there.
pub fn target(target: &str) -> Result<(), String> {
	let device = target.starts_with("/dev/") && !target.split('/').any(|part| part == "..");
	let port = target.get(..3).is_some_and(|com| com.eq_ignore_ascii_case("com"))
		&& target.len() > 3
		&& target.bytes().skip(3).all(|b| b.is_ascii_digit());
	let near = target.parse::<Ipv4Addr>().is_ok_and(|ip| {
		// 100.64.0.0/10 is what Tailscale and other private networks use.
		let shared = ip.octets()[0] == 100 && ip.octets()[1] & 0xC0 == 64;
		ip.is_private() || ip.is_link_local() || ip.is_loopback() || shared
	});
	if device || port || near {
		return Ok(());
	}
	Err(format!(
		"Refused: {target:?} is not a console on a cable or in a private network. target is a serial device \
		 (/dev/ttyACM0, COM3) or a private IPv4 address such as 192.168.1.20, never a host name. `vita find` in a \
		 terminal shows the address of the console."
	))
}

/// Refuse a path that this server must not change, before the console is asked.
pub fn changeable(path: &VitaPath) -> Result<(), String> {
	if vita_link::path::private(path) {
		return Err(format!(
			"Refused: {path} holds account or licence data, which this server never changes. The user can do that \
			 themself with the `vita` program."
		));
	}
	check_change(path, Access::Normal).map_err(|e| {
		let refused = link(e);
		if check_change(path, Access::System).is_ok() {
			format!("{refused} If the user wants this change, they can make it themself with `vita put --system`.")
		} else {
			refused
		}
	})
}

/// Refuse a path whose contents, or whose list of files, an agent must not see.
pub fn readable(path: &VitaPath) -> Result<(), String> {
	if vita_link::path::private(path) {
		return Err(format!(
			"Refused: {path} holds account or licence data, which this server never reads. The user can copy it \
			 themself with `vita get`."
		));
	}
	Ok(())
}

#[cfg(test)]
mod tests {
	use super::*;

	fn p(s: &str) -> VitaPath {
		s.parse().expect("a path")
	}

	#[test]
	fn messages_are_actionable() {
		assert!(link(Error::NotFound("ux0:x".into())).contains("ux0:x. list_files"));
		for e in [Error::Disconnected("x".into()), Error::Timeout("x".into())] {
			let m = link(e);
			assert!(m.contains("awake") && m.contains("vita doctor"), "{m}");
		}
		assert!(link(Error::PermissionDenied("/dev/ttyACM0".into())).contains("udev"));
		let m = link(Error::Refused("Could not promote directory (0x8001001C).".into()));
		assert!(m.contains("(0x8001001C). 0x8001001C (") && m.contains("ENOSPC"), "{m}");
		for text in ["no code", "0x", "0x8", "0x1234567é", "0xdeadbeef"] {
			let m = link(Error::Refused(text.into()));
			assert!(m.starts_with(&format!("The console refused: {text}. It may")), "{m}");
		}
	}

	#[test]
	fn only_the_user_changes_system_files() {
		assert!(changeable(&p("ux0:data/x")).is_ok());
		let system = changeable(&p("ur0:tai/config.txt")).expect_err("a system file");
		assert!(system.contains("`vita put --system`"), "{system}");
		for never in ["ur0:tai", "ux0:", "ux0:eex/boot_config.txt", "ur0:tai/boot_config.txt"] {
			let e = changeable(&p(never)).expect_err(never);
			assert!(e.contains("Refused") && !e.contains("--system"), "{e}");
		}
		assert!(readable(&p("ux0:license/app/X/a.rif")).is_err() && readable(&p("ur0:tai/config.txt")).is_ok());
		for licence in ["ux0:data/backup/act.dat", "ux0:pspemu/PSP/LICENSE/UP0001.rif"] {
			assert!(
				changeable(&p(licence)).is_err_and(|e| e.contains("Refused")),
				"{licence}"
			);
		}
	}

	#[test]
	fn consoles_are_near() {
		for near in [
			"/dev/ttyACM0",
			"/dev/serial/by-id/usb-x",
			"COM3",
			"com12",
			"192.168.1.20",
			"10.0.0.2",
			"172.16.0.1",
			"169.254.3.4",
			"127.0.0.1",
			"100.64.0.1",
			"100.127.255.254",
		] {
			assert_eq!(target(near), Ok(()), "{near}");
		}
		for far in [
			"",
			"vita.example",
			"localhost",
			"8.8.8.8",
			"172.32.0.1",
			"100.63.0.1",
			"100.128.0.1",
			"192.168.1.20.example",
			"192.168.1.20:1338",
			"fe80::1",
			"/dev/../tmp/x",
			"/tmp/x",
			"COM",
			"COMx",
			"com3.example",
			"żół",
		] {
			assert!(target(far).is_err_and(|e| e.contains("vita find")), "{far}");
		}
	}
}
