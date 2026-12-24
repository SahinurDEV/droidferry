//! File names: made safe for the target system, and never overwriting anything.

use std::collections::HashSet;

/// Longest name, in bytes, that we write to a local disk. Common file systems
/// stop at 255; this leaves room for the temporary-file suffix.
const MAX_LOCAL_BYTES: usize = 220;

const RESERVED: [&str; 4] = ["CON", "PRN", "AUX", "NUL"];

/// Turn a name that came from the phone into one that is safe on this
/// computer. A name is untrusted input: it must never leave the folder the
/// user picked, so separators and `..` cannot survive.
pub fn safe_local_name(name: &str) -> String {
    let mut out: String = name
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
            c if c.is_control() => '_',
            c => c,
        })
        .collect();
    // Windows drops trailing dots and spaces, which also covers "." and "..".
    out.truncate(out.trim_end_matches(['.', ' ']).len());

    let (stem, ext) = split_ext(&out);
    if out.len() > MAX_LOCAL_BYTES {
        let ext = if ext.len() <= 20 { ext } else { "" };
        let mut end = MAX_LOCAL_BYTES - ext.len();
        while !stem.is_char_boundary(end.min(stem.len())) {
            end -= 1;
        }
        out = format!("{}{}", &stem[..end.min(stem.len())], ext);
    }

    let device = out
        .split('.')
        .next()
        .unwrap_or("")
        .trim_end()
        .to_uppercase();
    let numbered = device.len() == 4
        && (device.starts_with("COM") || device.starts_with("LPT"))
        && device.ends_with(|c: char| c.is_ascii_digit() && c != '0');
    if RESERVED.contains(&device.as_str()) || numbered {
        out.insert(0, '_');
    }
    if out.is_empty() {
        out.push_str("unnamed");
    }
    out
}

/// "photo.jpg" -> ("photo", ".jpg"); ".nomedia" -> (".nomedia", "").
fn split_ext(name: &str) -> (&str, &str) {
    match name.rfind('.') {
        Some(i) if i > 0 => name.split_at(i),
        _ => (name, ""),
    }
}

/// The first free variant of `name`: "a.jpg", "a (1).jpg", "a (2).jpg", ...
/// `taken` holds lower-cased names, because Android, macOS and Windows all
/// treat "A.jpg" and "a.jpg" as the same file.
pub fn unique(name: &str, taken: &HashSet<String>) -> String {
    if !taken.contains(&name.to_lowercase()) {
        return name.to_owned();
    }
    let (stem, ext) = split_ext(name);
    (1..)
        .map(|n| format!("{stem} ({n}){ext}"))
        .find(|c| !taken.contains(&c.to_lowercase()))
        .expect("an endless range always finds a free name")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_cannot_escape_the_folder() {
        for bad in [
            "..",
            ".",
            "",
            "../../x",
            "..\\..\\x",
            "/etc/passwd",
            "C:\\x",
            "a\0b",
        ] {
            let safe = safe_local_name(bad);
            assert!(
                !safe.is_empty() && safe != "." && safe != "..",
                "{bad:?} -> {safe:?}"
            );
            assert!(
                !safe.contains(['/', '\\', ':', '\0']),
                "{bad:?} -> {safe:?}"
            );
        }
    }

    #[test]
    fn ordinary_names_are_untouched() {
        for ok in [
            "photo.jpg",
            ".nomedia",
            "আমার ছবি.png",
            "a b (1).tar.gz",
            "comet.txt",
        ] {
            assert_eq!(safe_local_name(ok), ok);
        }
    }

    #[test]
    fn windows_device_names_are_defused() {
        assert_eq!(safe_local_name("con.txt"), "_con.txt");
        assert_eq!(safe_local_name("COM1"), "_COM1");
    }

    #[test]
    fn long_names_keep_their_extension_and_stay_valid() {
        let safe = safe_local_name(&format!("{}.jpg", "ছ".repeat(200)));
        assert!(safe.len() <= MAX_LOCAL_BYTES && safe.ends_with(".jpg"));
    }

    #[test]
    fn unique_ignores_case_and_keeps_the_extension() {
        let taken = ["a.jpg", "a (1).jpg"].map(String::from).into();
        assert_eq!(unique("A.jpg", &taken), "A (2).jpg");
        assert_eq!(unique("b.jpg", &taken), "b.jpg");
    }
}
