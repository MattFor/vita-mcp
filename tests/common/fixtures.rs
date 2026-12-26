//! Small synthetic files, from the tests of vita-driver, so that the repository holds none of anyone else.

use std::io::Write;

pub const UNSAFE: u64 = 0x2F00_0000_0000_0001;
pub const SAFE: u64 = 0x2F00_0000_0000_0002;

/// A `PARAM.SFO` with text values.
pub fn sfo(values: &[(&str, &str)]) -> Vec<u8> {
	let (mut table, mut keys, mut data) = (Vec::new(), Vec::new(), Vec::new());
	for (key, value) in values {
		table.extend((keys.len() as u16).to_le_bytes());
		table.extend([4, 2]);
		for field in [value.len() + 1, value.len() + 1, data.len()] {
			table.extend((field as u32).to_le_bytes());
		}
		keys.extend(key.bytes().chain([0]));
		data.extend(value.bytes().chain([0]));
	}
	keys.resize(keys.len().next_multiple_of(4), 0);
	let start = 20 + table.len();
	let mut out = b"\0PSF\x01\x01\0\0".to_vec();
	for field in [start, start + keys.len(), values.len()] {
		out.extend((field as u32).to_le_bytes());
	}
	[out, table, keys, data].concat()
}

pub fn app_sfo(id: &str) -> Vec<u8> {
	sfo(&[("APP_VER", "01.02"), ("TITLE", "A\nGame"), ("TITLE_ID", id)])
}

/// A ZIP archive. A name that ends in `/` is a folder; `stored` files are not compressed.
pub fn zip(files: &[(&str, &[u8])], stored: bool) -> Vec<u8> {
	let mut out = Vec::new();
	let mut archive = rawzip::ZipArchiveWriter::new(&mut out);
	for (name, data) in files {
		// `verbatim`: the names of a hostile archive too.
		let name = rawzip::path::EntryPath::verbatim(name.as_bytes());
		let method = if stored {
			rawzip::CompressionMethod::STORE
		} else {
			rawzip::CompressionMethod::DEFLATE
		};
		let (mut entry, config) = archive.new_file(name).compression_method(method).start().unwrap();
		let sink: Box<dyn Write> = if stored {
			Box::new(&mut entry)
		} else {
			Box::new(flate2::write::DeflateEncoder::new(
				&mut entry,
				flate2::Compression::default(),
			))
		};
		let mut writer = config.wrap(sink);
		writer.write_all(data).unwrap();
		let (sink, descriptor) = writer.finish().unwrap();
		drop(sink);
		entry.finish(descriptor).unwrap();
	}
	archive.finish().unwrap();
	out
}

/// A package with an ordinary application.
pub fn vpk(id: &str, eboot: &[u8]) -> Vec<u8> {
	let sfo = app_sfo(id);
	zip(
		&[
			("eboot.bin", eboot),
			("sce_sys/param.sfo", &sfo),
			("sce_sys/icon0.png", &png(3)),
			("data/Level 1.txt", &b"level ".repeat(500)),
			("data/empty/", b""),
		],
		false,
	)
}

/// A whole picture of one pixel.
pub const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\x0DIHDR\0\0\0\x01\0\0\0\x01\x08\0\0\0\0:~\x9BU\0\0\0\x0AIDATx\x9Cc`\0\0\0\x02\0\x01H\xAF\xA4q\0\0\0\0IEND\xAEB`\x82";

/// The start of a PNG with this colour type.
pub fn png(colour: u8) -> Vec<u8> {
	let mut out = b"\x89PNG\r\n\x1a\n\0\0\0\x0DIHDR\0\0\0\x80\0\0\0\x80\x08".to_vec();
	out.push(colour);
	out.resize(100, 0);
	out
}

/// A module (`eboot.bin`) with these permissions, which imports functions by NID from libraries.
pub fn module(auth: u64, imports: &[(&str, &[u32])], compressed: bool) -> Vec<u8> {
	const BASE: u32 = 0x8100_0000;
	// The segment: description at 0x10, import table at 0x80, then names and NIDs.
	let table = 0x80;
	let mut extra = Vec::new();
	let mut rows = Vec::new();
	let extra_at = table + 0x34 * imports.len();
	for (name, nids) in imports {
		let name_at = BASE + (extra_at + extra.len()) as u32;
		extra.extend(name.bytes().chain([0]));
		extra.resize(extra.len().next_multiple_of(4), 0);
		let nids_at = BASE + (extra_at + extra.len()) as u32;
		extra.extend(nids.iter().flat_map(|n| n.to_le_bytes()));
		let mut row = vec![0; 0x34];
		row[0] = 0x34;
		put(&mut row, 6, &(nids.len() as u16).to_le_bytes());
		put(&mut row, 20, &name_at.to_le_bytes());
		put(&mut row, 28, &nids_at.to_le_bytes());
		rows.extend(row);
	}
	let mut code = vec![0; table];
	put(&mut code, 0x10 + 44, &(table as u32).to_le_bytes());
	put(&mut code, 0x10 + 48, &(extra_at as u32).to_le_bytes());
	code.extend(rows);
	code.extend(extra);
	code.resize(code.len() + 0x40, 0);

	let packed = if compressed {
		let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
		z.write_all(&code).unwrap();
		z.finish().unwrap()
	} else {
		code.clone()
	};
	let mut out = vec![0; 0x1000];
	put(&mut out, 0, b"SCE\0\x03\0\0\0");
	let (elf, programs, segments) = (0xA0, 0xE0, 0x120);
	for (at, value) in [
		(0x38, 0x80),
		(0x40, elf),
		(0x48, programs),
		(0x58, segments),
		(0x80, auth),
		(segments as usize, 0x1000),
		(segments as usize + 8, packed.len() as u64),
		(segments as usize + 16, if compressed { 2 } else { 1 }),
		(segments as usize + 24, 2),
	] {
		put(&mut out, at, &value.to_le_bytes());
	}
	put(&mut out, elf as usize, b"\x7FELF\x01\x01\x01");
	put(&mut out, elf as usize + 16, &0xFE04_u16.to_le_bytes());
	put(&mut out, elf as usize + 24, &0x10_u32.to_le_bytes());
	for (at, value) in [(0, 1), (8, BASE), (16, code.len() as u32)] {
		put(&mut out, programs as usize + at, &value.to_le_bytes());
	}
	out.extend(packed);
	out
}

pub fn put(data: &mut [u8], at: usize, value: &[u8]) {
	data[at..at + value.len()].copy_from_slice(value);
}

pub fn gzip(data: &[u8]) -> Vec<u8> {
	let mut z = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
	z.write_all(data).unwrap();
	z.finish().unwrap()
}

/// Where the application of [`core`] has its code in memory, and where its ELF file has it.
pub const CODE: u32 = 0x8113_0000;
pub const LINKED: u32 = 0x8100_0000;

/// A core file: one thread with a data abort at `CODE + 0x105`, a second one that waits, two modules, a stack.
pub fn core() -> Vec<u8> {
	let sp = 0x8300_0100_u32;
	let mut threads = list(2);
	for (id, name, stop, pc) in [
		(0x4001_0003, "ABCD00001", 0x3_0004, CODE + 0x104),
		(0x4001_0005, "worker\x1b[2J", 0, 0xE000_0000),
	] {
		let mut t = vec![0; 0xC8];
		put(&mut t, 0, &0xC8_u32.to_le_bytes());
		put(&mut t, 4, &u32::to_le_bytes(id));
		put(&mut t, 8, name.as_bytes());
		put(&mut t, 0x30, &1_u16.to_le_bytes());
		put(&mut t, 0x74, &u32::to_le_bytes(stop));
		put(&mut t, 0x9C, &u32::to_le_bytes(pc));
		threads.extend(t);
	}
	let mut registers = list(1);
	let mut r = vec![0; 0x178];
	put(&mut r, 0, &0x178_u32.to_le_bytes());
	put(&mut r, 4, &0x4001_0003_u32.to_le_bytes());
	for (n, value) in [(0, 0xDEAD), (13, sp), (14, CODE + 0x205), (15, CODE + 0x104)] {
		put(&mut r, 8 + 4 * n, &u32::to_le_bytes(value));
	}
	put(&mut r, 0x48, &0x30_u32.to_le_bytes());
	put(&mut r, 0x174, &0x1F0_u32.to_le_bytes());
	registers.extend(r);

	let mut modules = list(2);
	for (name, segments) in [
		("game.elf", &[(5, CODE, 0x1000), (6, 0x8200_0000, 0x500)][..]),
		("SceLibKernel", &[(5, 0xE000_0000, 0x8000)]),
	] {
		let mut m = vec![0; 0x50];
		put(&mut m, 0x24, name.as_bytes());
		put(&mut m, 0x48, &0x1234_5678_u32.to_le_bytes());
		put(&mut m, 0x4C, &(segments.len() as u32).to_le_bytes());
		for (attr, start, size) in segments {
			m.extend(
				[0x14, *attr, *start, *size, 0x1000]
					.iter()
					.flat_map(|v: &u32| v.to_le_bytes()),
			);
		}
		m.extend([0; 0x10]);
		modules.extend(m);
	}

	let mut notes = Vec::new();
	for (name, data) in [
		("THREAD_INFO", threads),
		("SOMETHING_ELSE", vec![1, 2, 3]),
		("THREAD_REG_INFO", registers),
		("MODULE_INFO", modules),
	] {
		for field in [name.len() + 1, data.len(), 0x1000] {
			notes.extend((field as u32).to_le_bytes());
		}
		notes.extend(name.bytes().chain([0]));
		notes.resize(notes.len().next_multiple_of(4), 0);
		notes.extend(data);
		notes.resize(notes.len().next_multiple_of(4), 0);
	}
	let mut stack = vec![0; 0x100];
	for word in [7, CODE + 0x309, 0x8200_0010, 0xE000_0021, CODE + 0x2000] {
		stack.extend(u32::to_le_bytes(word));
	}

	let stack_at = 0x200 + notes.len();
	let mut out = b"\x7FELF\x01\x01\x01".to_vec();
	out.resize(0x200, 0);
	put(&mut out, 28, &52_u32.to_le_bytes());
	put(&mut out, 44, &2_u16.to_le_bytes());
	// The later part first: the order of the headers says nothing.
	for (n, header) in [
		[1, stack_at as u32, sp - 0x100, 0, stack.len() as u32],
		[4, 0x200, 0, 0, notes.len() as u32],
	]
	.iter()
	.enumerate()
	{
		for (i, field) in header.iter().enumerate() {
			put(&mut out, 52 + 32 * n + 4 * i, &field.to_le_bytes());
		}
	}
	[out, notes, stack].concat()
}

fn list(count: u32) -> Vec<u8> {
	[1_u32.to_le_bytes(), count.to_le_bytes()].concat()
}

/// An unstripped ELF file with one function, `game::run()`, 0x100 to 0x300 bytes from the start of the code.
pub fn elf() -> Vec<u8> {
	let mut symbols = vec![0; 16];
	for field in [1, LINKED + 0x101, 0x200] {
		symbols.extend(u32::to_le_bytes(field));
	}
	// A global function in section 1.
	symbols.extend([0x12, 0, 1, 0]);
	let sections = [
		(".symtab", 2, symbols),
		(".strtab", 3, b"\0_ZN4game3runEv\0".to_vec()),
		(".shstrtab", 3, b"\0.symtab\0.strtab\0.shstrtab\0".to_vec()),
	];
	let mut out = vec![0; 0x100];
	let (mut headers, mut name) = (vec![0; 40], 1);
	for (title, kind, data) in &sections {
		let (link, entry) = if *kind == 2 { (2, 16) } else { (0, 0) };
		let row = [
			name,
			*kind,
			0,
			0,
			out.len() as u32,
			data.len() as u32,
			link,
			1,
			1,
			entry,
		];
		headers.extend(row.iter().flat_map(|v| v.to_le_bytes()));
		name += title.len() as u32 + 1;
		out.extend(data);
	}
	out.resize(out.len().next_multiple_of(4), 0);
	let table = out.len() as u32;
	out.extend(headers);
	put(&mut out, 0, b"\x7FELF\x01\x01\x01");
	for (at, value) in [(16, 2_u16), (18, 40), (42, 32), (44, 1), (46, 40), (48, 4), (50, 3)] {
		put(&mut out, at, &value.to_le_bytes());
	}
	for (at, value) in [(20, 1), (28, 52), (32, table)] {
		put(&mut out, at, &value.to_le_bytes());
	}
	// One loaded segment with code.
	for (n, field) in [1, 0, LINKED, LINKED, 0x100, 0x1000, 5, 0x1000].iter().enumerate() {
		put(&mut out, 52 + 4 * n, &u32::to_le_bytes(*field));
	}
	out
}
