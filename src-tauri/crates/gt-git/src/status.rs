//! Parser for `git status --porcelain=v2 --branch -z --untracked-files=all`.

use gt_core::{AppError, AppResult, BranchInfo, ChangeKind, RepoStatus, StatusEntry};

pub const STATUS_ARGS: [&str; 5] = ["status", "--porcelain=v2", "--branch", "-z", "--untracked-files=all"];

fn kind(c: char) -> AppResult<Option<ChangeKind>> {
    Ok(match c {
        '.' => None,
        'M' => Some(ChangeKind::Modified),
        'A' => Some(ChangeKind::Added),
        'D' => Some(ChangeKind::Deleted),
        'R' => Some(ChangeKind::Renamed),
        'C' => Some(ChangeKind::Copied),
        'T' => Some(ChangeKind::TypeChanged),
        'U' => Some(ChangeKind::Conflicted),
        other => return Err(AppError::Unknown(format!("unknown status code '{other}'"))),
    })
}

fn bad(line: &str) -> AppError {
    AppError::Unknown(format!("unparseable status record: {line}"))
}

pub fn parse(root: &str, raw: &str) -> AppResult<RepoStatus> {
    let mut status = RepoStatus {
        root: root.to_string(),
        ..Default::default()
    };
    let mut records = raw.split('\0').filter(|r| !r.is_empty());

    while let Some(rec) = records.next() {
        if let Some(h) = rec.strip_prefix("# ") {
            parse_header(&mut status.branch, h);
            continue;
        }
        // The tag is one char; a multibyte first char is malformed input, not a panic.
        let (tag, rest) = rec.split_at(rec.chars().next().map_or(0, char::len_utf8));
        let rest = rest.strip_prefix(' ').ok_or_else(|| bad(rec))?;
        match tag {
            "1" => {
                let f: Vec<&str> = rest.splitn(8, ' ').collect();
                if f.len() < 8 {
                    return Err(bad(rec));
                }
                status.entries.push(entry(f[0], f[1], f[7], None)?);
            }
            "2" => {
                let f: Vec<&str> = rest.splitn(9, ' ').collect();
                if f.len() < 9 {
                    return Err(bad(rec));
                }
                let orig = records.next().ok_or_else(|| bad(rec))?;
                status.entries.push(entry(f[0], f[1], f[8], Some(orig.to_string()))?);
            }
            "u" => {
                let f: Vec<&str> = rest.splitn(10, ' ').collect();
                if f.len() < 10 {
                    return Err(bad(rec));
                }
                let mut e = entry(f[0], f[1], f[9], None)?;
                // Unmerged paths are reported as a single conflicted state on both sides.
                e.staged = Some(ChangeKind::Conflicted);
                e.unstaged = Some(ChangeKind::Conflicted);
                status.entries.push(e);
            }
            "?" => status.entries.push(StatusEntry {
                path: rest.to_string(),
                orig_path: None,
                staged: None,
                unstaged: Some(ChangeKind::Untracked),
                xy: "??".into(),
                submodule: false,
            }),
            "!" => {} // ignored files are not requested, but tolerate them
            _ => return Err(bad(rec)),
        }
    }
    Ok(status)
}

fn entry(xy: &str, sub: &str, path: &str, orig: Option<String>) -> AppResult<StatusEntry> {
    let mut c = xy.chars();
    let (x, y) = (c.next().ok_or_else(|| bad(xy))?, c.next().ok_or_else(|| bad(xy))?);
    Ok(StatusEntry {
        path: path.to_string(),
        orig_path: orig,
        staged: kind(x)?,
        unstaged: kind(y)?,
        xy: xy.to_string(),
        submodule: sub.starts_with('S'),
    })
}

fn parse_header(b: &mut BranchInfo, h: &str) {
    if let Some(v) = h.strip_prefix("branch.oid ") {
        b.oid = (v != "(initial)").then(|| v.to_string());
    } else if let Some(v) = h.strip_prefix("branch.head ") {
        b.head = (v != "(detached)").then(|| v.to_string());
    } else if let Some(v) = h.strip_prefix("branch.upstream ") {
        b.upstream = Some(v.to_string());
    } else if let Some(v) = h.strip_prefix("branch.ab ") {
        for part in v.split(' ') {
            if let Some(n) = part.strip_prefix('+') {
                b.ahead = n.parse().unwrap_or(0);
            } else if let Some(n) = part.strip_prefix('-') {
                b.behind = n.parse().unwrap_or(0);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn nul(parts: &[&str]) -> String {
        parts.join("\0") + "\0"
    }

    #[test]
    fn parses_branch_headers() {
        let raw = nul(&[
            "# branch.oid 1234567890abcdef",
            "# branch.head feature/x",
            "# branch.upstream origin/feature/x",
            "# branch.ab +2 -1",
        ]);
        let s = parse("/r", &raw).unwrap();
        assert_eq!(s.branch.head.as_deref(), Some("feature/x"));
        assert_eq!(s.branch.upstream.as_deref(), Some("origin/feature/x"));
        assert_eq!((s.branch.ahead, s.branch.behind), (2, 1));
    }

    #[test]
    fn unborn_and_detached() {
        let raw = nul(&["# branch.oid (initial)", "# branch.head (detached)"]);
        let s = parse("/r", &raw).unwrap();
        assert_eq!(s.branch.oid, None);
        assert_eq!(s.branch.head, None);
    }

    #[test]
    fn parses_ordinary_rename_untracked_and_unmerged() {
        let h = "0000000000000000000000000000000000000000";
        let raw = nul(&[
            &format!("1 M. N... 100644 100644 100644 {h} {h} src/a b.rs"),
            &format!("1 .M N... 100644 100644 100644 {h} {h} README.md"),
            &format!("2 R. N... 100644 100644 100644 {h} {h} R100 new.rs"),
            "old.rs",
            "? notes.txt",
            &format!("u UU N... 100644 100644 100644 100644 {h} {h} {h} conflict.rs"),
        ]);
        let s = parse("/r", &raw).unwrap();
        assert_eq!(s.entries.len(), 5);
        assert_eq!(s.entries[0].path, "src/a b.rs");
        assert_eq!(s.entries[0].staged, Some(ChangeKind::Modified));
        assert_eq!(s.entries[0].unstaged, None);
        assert_eq!(s.entries[1].unstaged, Some(ChangeKind::Modified));
        assert_eq!(s.entries[2].orig_path.as_deref(), Some("old.rs"));
        assert_eq!(s.entries[2].staged, Some(ChangeKind::Renamed));
        assert_eq!(s.entries[3].unstaged, Some(ChangeKind::Untracked));
        assert_eq!(s.entries[4].staged, Some(ChangeKind::Conflicted));
    }

    #[test]
    fn rejects_garbage() {
        assert!(parse("/r", "1 XX\0").is_err());
        assert!(parse("/r", "9 nonsense\0").is_err());
        // Found by the property tests: a multibyte first character used to split inside the char.
        assert!(parse("/r", "\u{11d08}x\0").is_err());
    }
}
