//! The local file system, touched only at the explicit absolute paths of a call.

use std::ffi::OsStr;
use std::fs::{self, File};
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Component, Path, PathBuf, Prefix};

use vita_formats::vpk::is_archive;
use vita_formats::{Finding, Level, Vpk};
use vita_link::ops::local_name;

fn io(path: &Path, e: &std::io::Error) -> String {
	format!("{}: {e}", path.display())
}

/// An absolute local path; relative ones (and `~`, which is not expanded) are refused.
fn absolute(p: &str) -> Result<PathBuf, String> {
	let path = PathBuf::from(p);
	if !path.is_absolute() {
		return Err(format!(
			"Local path {p:?} is not absolute. Pass a full path such as /home/user/game.vpk (~ is not expanded)."
		));
	}
	// Windows signs in to any host that a path such as \\host\share names.
	match path.components().next() {
		Some(Component::Prefix(at)) if !matches!(at.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_)) => Err(format!(
			"Refused: {p:?} is not on a drive of this computer. Pass a path that starts with a drive letter."
		)),
		_ => Ok(path),
	}
}

/// A regular file that the server only looks into, such as a package.
pub fn file(p: &str) -> Result<PathBuf, String> {
	let path = absolute(p)?;
	let path = fs::canonicalize(&path).map_err(|e| io(&path, &e))?;
	if !path.is_file() {
		return Err(format!("{} is not a regular file.", path.display()));
	}
	Ok(path)
}

/// A regular file whose contents go to the console. It is opened once, so what is sent is what was checked.
pub struct Source {
	pub path: PathBuf,
	pub size: u64,
	/// The first bytes, which make a file a module. They are read once: no program can turn it into one after the check.
	start: Vec<u8>,
	/// The rest.
	file: File,
}

/// How a module starts.
const MODULE: &[u8] = b"SCE\0";

impl Source {
	pub fn open(p: &str) -> Result<Source, String> {
		let path = file(p)?;
		visible(&path, home().as_deref())?;
		let open = || {
			let mut file = File::open(&path)?;
			let mut start = Vec::new();
			file.by_ref().take(MODULE.len() as u64).read_to_end(&mut start)?;
			Ok((file.metadata()?.len(), start, file))
		};
		let (size, start, file) = open().map_err(|e| io(&path, &e))?;
		// Those of /proc: an empty file would replace the one on the console.
		if size == 0 && !start.is_empty() {
			return Err(format!(
				"{} is a special file of the system, which has no size. It cannot be sent.",
				path.display()
			));
		}
		Ok(Source {
			path,
			size,
			start,
			file,
		})
	}

	/// What is dangerous about the file on the console. Its contents decide whether it is a module or a package, never
	/// its name.
	pub fn check(&mut self) -> Result<Vec<Finding>, String> {
		let failed = |e: io::Error| io(&self.path, &e);
		if self.start == MODULE {
			// Another program could still change what the check reads, so a copy without a name is checked and sent.
			let mut copy = tempfile::tempfile().map_err(failed)?;
			self.size = io::copy(&mut self.start.as_slice().chain(&self.file), &mut copy).map_err(failed)?;
			self.start.clear();
			self.file = copy;
			self.file.rewind().map_err(failed)?;
			let name = self.path.file_name().unwrap_or_default().to_string_lossy();
			let found = vita_formats::check_module(&name, &self.file).map_err(failed)?;
			self.file.rewind().map_err(failed)?;
			return Ok(found);
		}
		let mut found = Vec::new();
		if is_archive(&self.file).map_err(failed)? {
			let vpk = Vpk::open(&self.file).map_err(|e| {
				format!(
					"Refused: {} is a ZIP archive, which the console can install as a package, and it cannot be checked: \
					 {e}. The user can copy it themself with `vita put`.",
					self.path.display()
				)
			})?;
			// Any other archive has no application, which is no fault of it.
			let package = vpk.find("sce_sys/param.sfo").is_some();
			found.extend(
				vpk.findings()
					.iter()
					.filter(|f| package || f.level != Level::Error)
					.cloned(),
			);
		}
		self.file
			.seek(SeekFrom::Start(self.start.len() as u64))
			.map_err(failed)?;
		Ok(found)
	}

	/// The contents, once, after [`Source::check`]. A file that grows is cut at its size.
	pub fn reader(&self) -> impl Read + '_ {
		self.start.as_slice().chain(&self.file).take(self.size)
	}
}

/// Where a download named `name` goes: into `p` if that is a folder, else to `p`. What would be refused is checked here,
/// so that it costs no transfer. The folder must exist, and links in its path are resolved first.
pub fn target(p: &str, name: &str, overwrite: bool) -> Result<PathBuf, String> {
	target_below(p, name, overwrite, home().as_deref())
}

fn target_below(p: &str, name: &str, overwrite: bool, home: Option<&Path>) -> Result<PathBuf, String> {
	let mut path = absolute(p)?;
	if path.is_dir() {
		path.push(name);
	}
	let (Some(folder), Some(name)) = (path.parent(), path.file_name()) else {
		return Err(format!("{} names no file.", path.display()));
	};
	let folder = fs::canonicalize(folder).map_err(|_| {
		format!(
			"The local folder {} does not exist; create it first or choose another path.",
			folder.display()
		)
	})?;
	// The resolved folder turns off the rules of Windows for names, and a file `con` could then not be deleted.
	let path = folder.join(local_name(&name.to_string_lossy()));
	// Windows also opens an existing file by a short name without the dot: `GITCON~1` is `.gitconfig`.
	visible(&fs::canonicalize(&path).unwrap_or_else(|_| path.clone()), home)?;
	match fs::symlink_metadata(&path) {
		Err(_) => Ok(path),
		Ok(meta) if meta.is_symlink() => Err(format!(
			"{} is a symbolic link, and a download never goes through one. Choose another path.",
			path.display()
		)),
		Ok(meta) if !meta.is_file() => Err(format!("{} is not a regular file.", path.display())),
		Ok(_) if !overwrite => Err(format!(
			"{} already exists. Pass overwrite: true to replace it, or choose another path.",
			path.display()
		)),
		Ok(_) => Ok(path),
	}
}

fn home() -> Option<PathBuf> {
	fs::canonicalize(std::env::home_dir()?).ok()
}

/// Refuse a resolved path with a hidden part below the home folder: keys, tokens, settings and Git hooks live there.
fn visible(path: &Path, home: Option<&Path>) -> Result<(), String> {
	// These two have no dot, but their systems hide them and programs keep their settings there.
	let settings = if cfg!(windows) {
		"AppData"
	} else if cfg!(target_os = "macos") {
		"Library"
	} else {
		".config"
	};
	let hidden = |part: &OsStr| part.as_encoded_bytes().starts_with(b".");
	// Other systems have this folder outside of the home folder.
	let temporary = |below: &Path| cfg!(windows) && below.starts_with("AppData/Local/Temp");
	let is_hidden = |below: &Path| {
		!temporary(below)
			&& (below.iter().any(hidden) || below.iter().next().is_some_and(|p| p.eq_ignore_ascii_case(settings)))
	};
	match home.and_then(|h| path.strip_prefix(h).ok()) {
		Some(below) if is_hidden(below) => Err(format!(
			"Refused: {} is in a hidden folder of the home folder, or is a hidden file there. Choose a visible path; do \
			 not look for another way.",
			path.display()
		)),
		_ => Ok(()),
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn rules() {
		let dir = tempfile::tempdir().expect("tempdir");
		let d = fs::canonicalize(dir.path()).expect("resolved");
		let at = |name: &str| d.join(name).to_str().expect("UTF-8").to_owned();
		for bad in ["rel/a", "~/a", ""] {
			assert!(file(bad).is_err() && target(bad, "a", true).is_err(), "{bad:?}");
		}
		assert_eq!(target(&at(""), "a.log", false), Ok(d.join("a.log")));
		assert_eq!(target(&at("b.log"), "a.log", false), Ok(d.join("b.log")));
		fs::write(at("b.log"), b"one").expect("written");
		let e = target(&at("b.log"), "a.log", false).expect_err("exists");
		assert!(e.contains("overwrite: true"), "{e}");
		assert_eq!(target(&at("b.log"), "a.log", true), Ok(d.join("b.log")));
		let e = target(&at("none/b.log"), "a.log", true).expect_err("no folder");
		assert!(e.contains("does not exist"), "{e}");
		fs::create_dir(at("a.log")).expect("folder");
		assert!(target(&at(""), "a.log", true).is_err(), "a folder of that name");
		assert!(target("/", "", true).is_err());
		assert!(file(&at("")).is_err() && file(&at("gone")).is_err() && file(&at("b.log")).is_ok());
	}

	#[cfg(windows)]
	#[test]
	fn rules_of_windows() {
		let dir = tempfile::tempdir().expect("tempdir");
		let d = fs::canonicalize(dir.path()).expect("resolved");
		let to = |p: &str| target_below(d.join(p).to_str().expect("UTF-8"), "con.txt", false, Some(&d));
		assert_eq!(to(""), Ok(d.join("_con.txt")));
		assert_eq!(to("NUL"), Ok(d.join("_NUL")));
		// `localhost` would answer, so only the rule refuses these.
		let there = dir.path().to_str().expect("UTF-8").replacen(':', "$", 1);
		for p in [
			format!(r"\\localhost\{there}"),
			format!(r"\\?\UNC\localhost\{there}"),
			r"\\.\C:\x".into(),
		] {
			for e in [file(&p).err(), target(&p, "x", true).err()] {
				assert!(e.is_some_and(|e| e.contains("not on a drive")), "{p}");
			}
		}
		fs::write(d.join(".gitconfig"), b"mine").expect("written");
		// Only a drive that makes short names has this one.
		if d.join("GITCON~1").exists() {
			assert!(to("GITCON~1").is_err_and(|e| e.contains("hidden")));
		}
		for folder in ["AppData/Local/Temp/.tmp1", "AppData/Local/Tempo", "AppData/Roaming"] {
			fs::create_dir_all(d.join(folder)).expect("folder");
		}
		assert!(to("AppData/Local/Temp/x").is_ok() && to("AppData/Local/Temp/.tmp1/x").is_ok());
		for p in [
			"AppData/Local/x",
			"AppData/Local/Tempo/x",
			"appdata/Roaming/x",
			"AppData/Local/Temp/../../Roaming/x",
		] {
			assert!(to(p).is_err_and(|e| e.contains("hidden")), "{p}");
		}
	}

	#[test]
	fn hidden_folders_of_the_home_folder() {
		let dir = tempfile::tempdir().expect("tempdir");
		let home = fs::canonicalize(dir.path()).expect("resolved");
		for folder in [".ssh", "work/game/.git/hooks", "visible"] {
			fs::create_dir_all(home.join(folder)).expect("folder");
		}
		let to = |p: &str| target_below(home.join(p).to_str().expect("UTF-8"), "config", true, Some(&home));
		for p in [
			".ssh",
			".ssh/authorized_keys",
			".bashrc",
			"work/game/.git/hooks/pre-commit",
			"visible/../.ssh",
			"visible/../.ssh/x",
			".ssh/../.ssh/x",
		] {
			let e = to(p).expect_err(p);
			assert!(e.contains("Refused") && e.contains("hidden"), "{p}: {e}");
		}
		assert_eq!(to("visible/x"), Ok(home.join("visible/x")));
		assert_eq!(to(".ssh/../visible/x"), Ok(home.join("visible/x")));
		assert!(
			target_below(
				home.join("visible").to_str().expect("UTF-8"),
				".profile",
				true,
				Some(&home)
			)
			.is_err()
		);

		#[cfg(unix)]
		{
			use std::os::unix::fs::symlink;
			symlink(home.join(".ssh"), home.join("visible/keys")).expect("link");
			symlink(home.join(".ssh/new"), home.join("visible/file")).expect("link");
			let e = to("visible/keys/x").expect_err("a link to a hidden folder");
			assert!(e.contains("hidden"), "{e}");
			let e = to("visible/file").expect_err("a link");
			assert!(e.contains("symbolic link"), "{e}");
			fs::write(home.join(".ssh/id"), b"secret").expect("written");
			symlink(home.join(".ssh/id"), home.join("visible/id")).expect("link");
			let id = file(home.join("visible/id").to_str().expect("UTF-8")).expect("resolved");
			assert!(visible(&id, Some(&home)).is_err());
		}
	}
}
