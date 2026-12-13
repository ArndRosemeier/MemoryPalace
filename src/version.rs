//! The app's version and its "What's new" list, both from `CHANGELOG.md`
//! (built in). Every push to main adds one entry with
//! `python tools/bump_version.py "what it brings"`: 0.100, 0.101, ...

static CHANGELOG: &str = include_str!("../CHANGELOG.md");

/// One version's entry: its number, date and notes.
pub struct Entry {
    pub version: &'static str,
    pub date: &'static str,
    pub notes: Vec<&'static str>,
}

/// Every entry, newest first.
pub fn entries() -> Vec<Entry> {
    let mut out: Vec<Entry> = Vec::new();
    for line in CHANGELOG.lines() {
        if let Some(head) = line.strip_prefix("## ") {
            let (version, rest) = head.split_once(' ').unwrap_or((head, ""));
            out.push(Entry { version, date: rest.trim_matches(|c| c == '(' || c == ')' || c == ' '), notes: Vec::new() });
        } else if let (Some(note), Some(e)) = (line.strip_prefix("- "), out.last_mut()) {
            e.notes.push(note);
        }
    }
    out
}

/// The newest version, "0.100".
pub fn current() -> &'static str {
    CHANGELOG.lines().find_map(|l| l.strip_prefix("## ")).and_then(|h| h.split(' ').next()).unwrap_or("?")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_changelog_starts_with_a_version_and_every_entry_has_notes() {
        let e = entries();
        assert!(!e.is_empty());
        assert_eq!(e[0].version, current());
        let (major, minor) = current().split_once('.').unwrap();
        assert!(major.parse::<u32>().is_ok() && minor.len() == 3 && minor.parse::<u32>().is_ok(), "{}", current());
        assert!(e.iter().all(|e| !e.notes.is_empty()), "an entry without notes");
    }
}
