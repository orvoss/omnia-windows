//! File names that are safe to create on every system omnia runs on, from names other people chose (a message's file,
//! a file copied on another device).
//!
//! Windows refuses (or, worse, opens a device for) some names whatever folder they're in: `CON`, `PRN`, `AUX`, `NUL`,
//! `COM0`-`COM9` and `LPT0`-`LPT9` (also with superscript digits), `CONIN$` and `CONOUT$`, in any case, bare or with any
//! extension (`nul.txt`, `LPT1.tar.gz`). It also drops trailing dots and spaces, so `foo... ` would become another
//! name than the one asked for.

/// Whether `name` is one Windows keeps for a device: its part before the first `.` (trailing spaces ignored, as
/// Windows does) is a reserved device name, in any case.
pub fn is_windows_reserved(name: &str) -> bool {
    let base = name.split('.').next().unwrap_or("").trim_end_matches(' ').to_ascii_uppercase();
    if matches!(base.as_str(), "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$") {
        return true;
    }
    let Some(digit) = base.strip_prefix("COM").or_else(|| base.strip_prefix("LPT")) else {
        return false;
    };
    let mut chars = digit.chars();
    matches!((chars.next(), chars.next()), (Some('0'..='9' | '¹' | '²' | '³'), None))
}

/// `name` made safe for a folder of ours if it would be a device name on Windows (`CON.txt` becomes `_CON.txt`), else
/// as it is.
pub fn avoid_windows_reserved(name: &str) -> String {
    if is_windows_reserved(name) { format!("_{name}") } else { name.to_owned() }
}

/// A file name that is safe to create in a folder of ours on any system: only the last part of a path, no characters
/// Windows refuses (`<>:"/\|?*`) or control characters, no leading/trailing spaces or trailing dots, not a device name,
/// and never empty, `.` or `..` (`file` then).
pub fn safe_file_name(name: &str) -> String {
    let last = name.rsplit(['/', '\\']).next().unwrap_or("");
    let cleaned: String = last.chars().map(|c| if c.is_control() || "<>:\"|?*".contains(c) { '_' } else { c }).collect();
    let cleaned = cleaned.trim().trim_end_matches(['.', ' ']);
    if cleaned.is_empty() {
        return "file".to_owned();
    }
    avoid_windows_reserved(cleaned)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn device_names_are_recognised_in_any_case_and_with_extensions() {
        for name in ["CON", "con", "Nul", "nul.txt", "PRN.", "aux.tar.gz", "COM1", "com9.log", "LPT1.tar.gz", "lpt0", "COM¹", "CON .txt", "conin$", "CONOUT$.x"] {
            assert!(is_windows_reserved(name), "{name}");
        }
        for name in ["CONSOLE", "con1", "COM10", "LPT", "COM", "nul_", "a.con", "file.txt", "", ".con", "LPTx"] {
            assert!(!is_windows_reserved(name), "{name}");
        }
    }

    #[test]
    fn file_names_stay_in_their_folder_and_are_valid_on_windows() {
        assert_eq!(safe_file_name("clip.mp4"), "clip.mp4");
        assert_eq!(safe_file_name("../../etc/passwd"), "passwd");
        assert_eq!(safe_file_name("../evil"), "evil");
        assert_eq!(safe_file_name("..\\..\\evil.exe"), "evil.exe");
        assert_eq!(safe_file_name("C:\\x\\a:b.mp4"), "a_b.mp4");
        assert_eq!(safe_file_name(".."), "file");
        assert_eq!(safe_file_name("."), "file");
        assert_eq!(safe_file_name(""), "file");
        assert_eq!(safe_file_name("dir/"), "file");
        assert_eq!(safe_file_name("name. "), "name");
        assert_eq!(safe_file_name("foo... "), "foo");
        assert_eq!(safe_file_name("a\u{0}b\nc.txt"), "a_b_c.txt");
        assert_eq!(safe_file_name("what?<>|*\".txt"), "what______.txt");
        assert_eq!(safe_file_name("CON"), "_CON");
        assert_eq!(safe_file_name("nul.txt"), "_nul.txt");
        assert_eq!(safe_file_name("LPT1.tar.gz"), "_LPT1.tar.gz");
        assert_eq!(safe_file_name("con. "), "_con");
        assert_eq!(safe_file_name(".bashrc"), ".bashrc");
        assert_eq!(safe_file_name("Résumé 2026.pdf"), "Résumé 2026.pdf");
    }
}
