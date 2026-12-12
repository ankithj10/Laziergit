//! Parser for `git diff --no-color` unified output (single file).

use gt_core::{DiffLine, FileDiff, Hunk, LineKind};

/// Hard cap on rendered diff lines so a huge generated file cannot freeze the UI.
pub const MAX_LINES: usize = 5000;

fn parse_range(h: &str) -> Option<(u32, u32)> {
    // "@@ -12,3 +14,4 @@ ctx"
    let rest = h.strip_prefix("@@ -")?;
    let (old, rest) = rest.split_once(" +")?;
    let (new, _) = rest.split_once(" @@")?;
    let start = |s: &str| s.split(',').next()?.parse::<u32>().ok();
    Some((start(old)?, start(new)?))
}

pub fn parse(path: &str, raw: &str) -> FileDiff {
    let mut out = FileDiff {
        path: path.to_string(),
        ..Default::default()
    };
    let (mut old_no, mut new_no) = (0u32, 0u32);
    let mut total = 0usize;
    let mut in_hunk = false;

    for line in raw.split('\n') {
        if line.starts_with("@@") {
            let (o, n) = parse_range(line).unwrap_or((1, 1));
            old_no = o;
            new_no = n;
            in_hunk = true;
            out.hunks.push(Hunk {
                header: line.to_string(),
                lines: Vec::new(),
            });
            continue;
        }
        if !in_hunk {
            if line.starts_with("Binary files ") || line.starts_with("GIT binary patch") {
                out.binary = true;
            }
            continue;
        }
        let Some(hunk) = out.hunks.last_mut() else { continue };
        let line = line.strip_suffix('\r').unwrap_or(line);
        let (kind, text) = match line.chars().next() {
            Some('+') => (LineKind::Add, &line[1..]),
            Some('-') => (LineKind::Del, &line[1..]),
            Some(' ') => (LineKind::Context, &line[1..]),
            Some('\\') => (LineKind::Meta, line),
            // Trailing empty record after the final newline.
            _ => continue,
        };
        if total >= MAX_LINES {
            out.truncated = true;
            break;
        }
        total += 1;
        let (o, n) = match kind {
            LineKind::Add => {
                let r = (None, Some(new_no));
                new_no += 1;
                r
            }
            LineKind::Del => {
                let r = (Some(old_no), None);
                old_no += 1;
                r
            }
            LineKind::Context => {
                let r = (Some(old_no), Some(new_no));
                old_no += 1;
                new_no += 1;
                r
            }
            LineKind::Meta => (None, None),
        };
        hunk.lines.push(DiffLine {
            kind,
            old_no: o,
            new_no: n,
            text: text.to_string(),
        });
    }
    out
}

/// All-added diff for an untracked file (git diff does not report those).
pub fn untracked(path: &str, bytes: &[u8]) -> FileDiff {
    let mut out = FileDiff {
        path: path.to_string(),
        ..Default::default()
    };
    if bytes.contains(&0) {
        out.binary = true;
        return out;
    }
    let text = String::from_utf8_lossy(bytes);
    let mut lines: Vec<DiffLine> = Vec::new();
    for (i, l) in text.split_inclusive('\n').enumerate() {
        if i >= MAX_LINES {
            out.truncated = true;
            break;
        }
        let t = l.strip_suffix('\n').unwrap_or(l);
        let t = t.strip_suffix('\r').unwrap_or(t);
        lines.push(DiffLine {
            kind: LineKind::Add,
            old_no: None,
            new_no: Some(i as u32 + 1),
            text: t.to_string(),
        });
    }
    if !lines.is_empty() {
        out.hunks.push(Hunk {
            header: format!("@@ -0,0 +1,{} @@", lines.len()),
            lines,
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_hunk_with_numbers() {
        let raw = "diff --git a/f b/f\nindex 1..2 100644\n--- a/f\n+++ b/f\n@@ -1,3 +1,3 @@ fn x\n a\n-b\n+B\n c\n";
        let d = parse("f", raw);
        assert_eq!(d.hunks.len(), 1);
        let l = &d.hunks[0].lines;
        assert_eq!(l.len(), 4);
        assert_eq!((l[0].old_no, l[0].new_no), (Some(1), Some(1)));
        assert_eq!((l[1].kind, l[1].old_no, l[1].new_no), (LineKind::Del, Some(2), None));
        assert_eq!((l[2].kind, l[2].old_no, l[2].new_no), (LineKind::Add, None, Some(2)));
        assert_eq!(l[3].new_no, Some(3));
    }

    #[test]
    fn detects_binary_and_no_eol() {
        assert!(parse("x", "diff --git a/x b/x\nBinary files a/x and b/x differ\n").binary);
        let d = parse("f", "@@ -1 +1 @@\n-a\n\\ No newline at end of file\n+b\n");
        assert_eq!(d.hunks[0].lines[1].kind, LineKind::Meta);
    }

    #[test]
    fn truncates_huge_diffs() {
        let mut raw = String::from("@@ -0,0 +1,6000 @@\n");
        for i in 0..6000 {
            raw.push_str(&format!("+l{i}\n"));
        }
        let d = parse("big", &raw);
        assert!(d.truncated);
        assert_eq!(d.hunks[0].lines.len(), MAX_LINES);
    }

    #[test]
    fn untracked_is_all_adds() {
        let d = untracked("n.txt", b"a\r\nb");
        assert_eq!(d.hunks[0].lines.len(), 2);
        assert_eq!(d.hunks[0].lines[0].text, "a");
        assert!(untracked("b", b"\x00\x01").binary);
    }
}
