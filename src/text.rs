//! Text of the console on its way to an agent.

use serde_json::Value;

/// `text` without control characters, except line breaks and tabs, and without the characters that hide or reorder text.
pub fn clean(text: &str) -> String {
	text.replace("\r\n", "\n")
		.replace('\r', "\n")
		.chars()
		.filter(|&c| matches!(c, '\n' | '\t') || !hidden(c))
		.collect()
}

fn hidden(c: char) -> bool {
	let reorders = matches!(c, '\u{61C}' | '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}');
	// The joiners U+200C and U+200D stay: some scripts and pictures need them.
	let empty = matches!(c, '\u{200B}' | '\u{2060}' | '\u{FEFF}');
	// Tag characters and the variation selectors of rare kanji: each can carry a byte of hidden text.
	c.is_control() || reorders || empty || matches!(c, '\u{E0000}'..='\u{E007F}' | '\u{E0100}'..='\u{E01EF}')
}

/// `text` with at most `max` characters, and a mark if that is not all of it.
pub fn cut(text: &str, max: usize) -> String {
	match text.char_indices().nth(max) {
		Some((end, _)) => format!("{}…", &text[..end]),
		None => text.to_owned(),
	}
}

/// [`clean`] every string of a result. Its keys are the server's own.
pub fn clean_json(value: &mut Value) {
	match value {
		Value::String(s) => *s = clean(s),
		Value::Array(a) => a.iter_mut().for_each(clean_json),
		Value::Object(o) => o.values_mut().for_each(clean_json),
		_ => {}
	}
}

/// The text of a part of a file, and how many of its bytes it covers. A character that is cut at the end is left for the
/// next part.
pub fn decode(data: &[u8]) -> (String, usize) {
	let end = match std::str::from_utf8(data) {
		Err(e) if e.error_len().is_none() && e.valid_up_to() > 0 => e.valid_up_to(),
		_ => data.len(),
	};
	(String::from_utf8_lossy(&data[..end]).into_owned(), end)
}

/// Seconds since 1970 as `2025-11-17T17:20:00Z`.
pub fn iso8601(secs: i64) -> String {
	let (days, rem) = (secs.div_euclid(86_400), secs.rem_euclid(86_400));
	// Howard Hinnant's civil_from_days.
	let z = days.saturating_add(719_468);
	let (era, doe) = (z.div_euclid(146_097), z.rem_euclid(146_097));
	let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
	let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
	let mp = (5 * doy + 2) / 153;
	let day = doy - (153 * mp + 2) / 5 + 1;
	let month = if mp < 10 { mp + 3 } else { mp - 9 };
	let year = yoe + era * 400 + i64::from(month <= 2);
	format!(
		"{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
		rem / 3600,
		rem % 3600 / 60,
		rem % 60
	)
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn cleans() {
		assert_eq!(
			clean("a\x1b[31mb\0c\u{7f}\u{9b}\r\nd\re\tf 日本 é"),
			"a[31mbc\nd\ne\tf 日本 é"
		);
		assert_eq!(clean("x\u{202E}y\u{2066}z\u{E0041}\u{E0062}!"), "xyz!");
		assert_eq!(clean("a\u{61C}b\u{200B}\u{2060}\u{FEFF}c\u{E0148}\u{E0159}d"), "abcd");
		assert_eq!((cut("żółć", 4), cut("żółć", 3)), ("żółć".into(), "żół…".into()));
		let mut v = serde_json::json!({ "a": ["\x07b", { "c": "\u{202E}d" }], "n": 1 });
		clean_json(&mut v);
		assert_eq!(v, serde_json::json!({ "a": ["b", { "c": "d" }], "n": 1 }));
	}

	#[test]
	fn decodes_parts() {
		let text = "zażółć";
		for cut in 0..=text.len() {
			let (first, n) = decode(&text.as_bytes()[..cut]);
			let (second, m) = decode(&text.as_bytes()[n..]);
			assert_eq!(first + &second, text, "cut at {cut}");
			assert_eq!(n + m, text.len());
		}
		// Never 0 bytes of something, or a reader would not get on.
		assert_eq!(decode(b"\xE6\x97"), ("\u{FFFD}".into(), 2));
		assert_eq!(decode(b"a\xFFb"), ("a\u{FFFD}b".into(), 3));
		assert_eq!(decode(b""), (String::new(), 0));
	}

	#[test]
	fn timestamps() {
		assert_eq!(iso8601(0), "1970-01-01T00:00:00Z");
		assert_eq!(iso8601(1_763_400_000), "2025-11-17T17:20:00Z");
		assert_eq!(iso8601(951_782_400), "2000-02-29T00:00:00Z");
		assert_eq!(iso8601(4_102_444_799), "2099-12-31T23:59:59Z");
		// A dump's name can hold any number.
		iso8601(i64::MAX);
		iso8601(i64::MIN);
	}
}
