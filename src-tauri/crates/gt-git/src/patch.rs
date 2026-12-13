//! Partial staging: build a minimal patch from a hunk/line selection and apply it to the index.
//!
//! The builder works on raw diff text (not `FileDiff`, which strips `\r`) so CRLF files and
//! "no newline" markers survive the round trip. Line indices match `FileDiff` hunk line indices:
//! both skip the same records, so the UI can address a line as `(hunk header, index)`.

use crate::repo::{check_arg, Repo};
use gt_core::{AppError, AppResult, DiffOptions, HunkSelection};
use std::collections::HashSet;

/// One hunk of raw diff text. Each line keeps its leading marker (`+`, `-`, ` `, `\`) and any `\r`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawHunk {
    pub header: String,
    pub lines: Vec<String>,
}

pub fn parse_raw(raw: &str) -> Vec<RawHunk> {
    let mut hunks: Vec<RawHunk> = Vec::new();
    for line in raw.split('\n') {
        if line.starts_with("@@") {
            hunks.push(RawHunk {
                header: line.strip_suffix('\r').unwrap_or(line).to_string(),
                lines: Vec::new(),
            });
        } else if let Some(h) = hunks.last_mut() {
            // Same record filter as `diff::parse`, so indices agree.
            if matches!(line.chars().next(), Some('+' | '-' | ' ' | '\\')) {
                h.lines.push(line.to_string());
            }
        }
    }
    hunks
}

/// `(old_start, new_start, trailing section text)` from `@@ -a[,b] +c[,d] @@ text`.
fn header_parts(h: &str) -> Option<(u32, u32, &str)> {
    let rest = h.strip_prefix("@@ -")?;
    let (old, rest) = rest.split_once(" +")?;
    let (new, tail) = rest.split_once(" @@")?;
    let start = |s: &str| s.split(',').next()?.parse::<u32>().ok();
    Some((start(old)?, start(new)?, tail))
}

/// Build a patch containing only the selected changes, or `None` if nothing is selected.
///
/// * forward (`reverse == false`, staging): unselected additions are dropped, unselected
///   deletions become context. Apply with `git apply --cached`.
/// * reverse (unstaging): unselected additions become context, unselected deletions are dropped.
///   Apply with `git apply --cached --reverse`.
pub fn build_patch(path: &str, hunks: &[RawHunk], picks: &[HunkSelection], reverse: bool) -> AppResult<Option<String>> {
    let mut out = String::new();
    for pick in picks {
        let hunk = hunks.iter().find(|h| h.header == pick.header).ok_or_else(|| {
            AppError::Conflict("the file changed since it was displayed; reselect and try again".into())
        })?;
        let chosen: HashSet<u32> = pick.lines.iter().copied().collect();
        let mut body = String::new();
        let (mut old_n, mut new_n, mut any) = (0u32, 0u32, false);
        let mut prev_kept = false;
        for (i, line) in hunk.lines.iter().enumerate() {
            let selected = chosen.contains(&(i as u32));
            let text = &line[line.chars().next().map_or(0, char::len_utf8)..];
            let marker = line.chars().next().unwrap_or(' ');
            let emit = |m: char, body: &mut String| {
                body.push(m);
                body.push_str(text);
                body.push('\n');
            };
            match marker {
                ' ' => {
                    emit(' ', &mut body);
                    old_n += 1;
                    new_n += 1;
                    prev_kept = true;
                }
                '+' if selected => {
                    emit('+', &mut body);
                    new_n += 1;
                    any = true;
                    prev_kept = true;
                }
                '-' if selected => {
                    emit('-', &mut body);
                    old_n += 1;
                    any = true;
                    prev_kept = true;
                }
                '+' if reverse => {
                    emit(' ', &mut body);
                    old_n += 1;
                    new_n += 1;
                    prev_kept = true;
                }
                '-' if !reverse => {
                    emit(' ', &mut body);
                    old_n += 1;
                    new_n += 1;
                    prev_kept = true;
                }
                '+' | '-' => prev_kept = false,
                // "\ No newline at end of file" belongs to the line before it.
                _ => {
                    if prev_kept {
                        body.push_str(line);
                        body.push('\n');
                    }
                }
            }
        }
        if !any {
            continue;
        }
        let (old_start, new_start, tail) =
            header_parts(&hunk.header).ok_or_else(|| AppError::Unknown(format!("bad hunk header: {}", hunk.header)))?;
        // The side that exists in the target decides where the patch lands.
        let start = if reverse { new_start } else { old_start };
        out.push_str(&format!("@@ -{start},{old_n} +{start},{new_n} @@{tail}\n"));
        out.push_str(&body);
    }
    if out.is_empty() {
        return Ok(None);
    }
    Ok(Some(format!("--- a/{path}\n+++ b/{path}\n{out}")))
}

impl Repo {
    /// Raw bytes of the unstaged (or staged) diff for one file, exactly as the UI's diff was produced.
    fn raw_diff(&self, path: &str, unstaged: bool, context: u32) -> AppResult<Vec<u8>> {
        let mut args = vec!["diff".to_string()];
        if !unstaged {
            args.push("--cached".into());
        }
        args.extend(["--no-color", "--no-ext-diff", "--no-renames"].map(String::from));
        args.push(format!("-U{}", context.min(DiffOptions::MAX_CONTEXT)));
        args.extend(["--".to_string(), path.to_string()]);
        Ok(self.git.read(&self.root, args)?.stdout)
    }

    /// Stage (`stage == true`) or unstage the selected hunks/lines of one file.
    /// The diff is re-read here and each selection must match a current hunk header, so a file
    /// that changed since it was shown fails cleanly instead of staging the wrong lines.
    /// `context` must equal the context the UI diffed with, because hunk headers depend on it.
    pub fn apply_selection(&self, path: &str, picks: &[HunkSelection], stage: bool, context: u32) -> AppResult<()> {
        check_arg("path", path)?;
        if stage {
            // An untracked file has no diff until git knows about it; record intent to add.
            let tracked = self
                .git
                .read(&self.root, ["ls-files", "--error-unmatch", "--", path])
                .is_ok();
            if !tracked {
                self.git.write(&self.root, ["add", "-N", "--", path])?;
            }
        }
        let raw = self.raw_diff(path, stage, context)?;
        let text = String::from_utf8(raw)
            .map_err(|_| AppError::InvalidArgument("file is not valid UTF-8; stage the whole file instead".into()))?;
        let Some(patch) = build_patch(path, &parse_raw(&text), picks, !stage)? else {
            return Ok(());
        };
        let mut args = vec!["apply", "--cached", "--recount", "--whitespace=nowarn"];
        if !stage {
            args.push("--reverse");
        }
        args.push("-");
        self.git.write_stdin(&self.root, args, patch.as_bytes()).map(|_| ())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sel(header: &str, lines: &[u32]) -> HunkSelection {
        HunkSelection {
            header: header.into(),
            lines: lines.to_vec(),
        }
    }

    fn hunks() -> Vec<RawHunk> {
        parse_raw("diff --git a/f b/f\n--- a/f\n+++ b/f\n@@ -1,4 +1,5 @@ ctx\n a\n-b\n+B\n+extra\n c\n d\n")
    }

    #[test]
    fn raw_parse_keeps_markers_and_cr() {
        let h = parse_raw("@@ -1 +1 @@\n-a\r\n+b\r\n\\ No newline at end of file\n");
        assert_eq!(h[0].lines, vec!["-a\r", "+b\r", "\\ No newline at end of file"]);
    }

    #[test]
    fn stages_only_selected_addition() {
        // lines: 0 ' a', 1 '-b', 2 '+B', 3 '+extra', 4 ' c', 5 ' d'
        let p = build_patch("f", &hunks(), &[sel("@@ -1,4 +1,5 @@ ctx", &[3])], false)
            .unwrap()
            .unwrap();
        // '-b' stays as context, '+B' dropped, '+extra' added.
        assert_eq!(p, "--- a/f\n+++ b/f\n@@ -1,4 +1,5 @@ ctx\n a\n b\n+extra\n c\n d\n");
    }

    #[test]
    fn stages_replacement_pair() {
        let p = build_patch("f", &hunks(), &[sel("@@ -1,4 +1,5 @@ ctx", &[1, 2])], false)
            .unwrap()
            .unwrap();
        assert_eq!(p, "--- a/f\n+++ b/f\n@@ -1,4 +1,4 @@ ctx\n a\n-b\n+B\n c\n d\n");
    }

    #[test]
    fn reverse_keeps_unselected_additions_as_context() {
        let p = build_patch("f", &hunks(), &[sel("@@ -1,4 +1,5 @@ ctx", &[3])], true)
            .unwrap()
            .unwrap();
        assert_eq!(p, "--- a/f\n+++ b/f\n@@ -1,4 +1,5 @@ ctx\n a\n B\n+extra\n c\n d\n");
    }

    #[test]
    fn no_eol_marker_follows_its_line() {
        let h = parse_raw("@@ -1 +1 @@\n-a\n\\ No newline at end of file\n+b\n\\ No newline at end of file\n");
        // Select only the addition: the deletion becomes context and keeps its marker.
        let p = build_patch("f", &h, &[sel("@@ -1 +1 @@", &[2])], false)
            .unwrap()
            .unwrap();
        assert!(
            p.contains(" a\n\\ No newline at end of file\n+b\n\\ No newline at end of file\n"),
            "{p}"
        );
        // Select only the deletion: the dropped addition takes its marker with it.
        let p = build_patch("f", &h, &[sel("@@ -1 +1 @@", &[0])], false)
            .unwrap()
            .unwrap();
        assert!(p.ends_with("-a\n\\ No newline at end of file\n"), "{p}");
    }

    #[test]
    fn empty_selection_and_stale_header() {
        assert_eq!(
            build_patch("f", &hunks(), &[sel("@@ -1,4 +1,5 @@ ctx", &[])], false).unwrap(),
            None
        );
        assert!(matches!(
            build_patch("f", &hunks(), &[sel("@@ -9 +9 @@", &[1])], false),
            Err(AppError::Conflict(_))
        ));
    }
}
