//! Conflict markers: parsing, per-block resolution, and whole-file resolution.

use crate::repo::{check_arg, Repo};
use gt_core::{AppError, AppResult, ChangeKind, ConflictFile, ConflictSegment, Resolution};

#[derive(PartialEq)]
enum State {
    Text,
    Ours,
    Base,
    Theirs,
}

fn marker(line: &str, ch: char) -> Option<&str> {
    let body = line.trim_end_matches(['\r', '\n']);
    let n = body.chars().take_while(|c| *c == ch).count();
    if n != 7 {
        return None;
    }
    let rest = &body[7..];
    (rest.is_empty() || rest.starts_with(' ')).then(|| rest.trim())
}

pub fn parse(text: &str) -> AppResult<Vec<ConflictSegment>> {
    let malformed = || AppError::Unknown("malformed conflict markers".into());
    let mut segs: Vec<ConflictSegment> = Vec::new();
    let (mut plain, mut ours, mut base, mut theirs) = (String::new(), String::new(), String::new(), String::new());
    let (mut ours_label, mut has_base) = (String::new(), false);
    let mut state = State::Text;

    for line in text.split_inclusive('\n') {
        match state {
            State::Text => {
                if let Some(label) = marker(line, '<') {
                    if !plain.is_empty() {
                        segs.push(ConflictSegment::Text {
                            text: std::mem::take(&mut plain),
                        });
                    }
                    ours_label = label.to_string();
                    has_base = false;
                    state = State::Ours;
                } else {
                    plain.push_str(line);
                }
            }
            State::Ours => {
                if marker(line, '|').is_some() {
                    has_base = true;
                    state = State::Base;
                } else if marker(line, '=').is_some() {
                    state = State::Theirs;
                } else {
                    ours.push_str(line);
                }
            }
            State::Base => {
                if marker(line, '=').is_some() {
                    state = State::Theirs;
                } else {
                    base.push_str(line);
                }
            }
            State::Theirs => {
                if let Some(label) = marker(line, '>') {
                    segs.push(ConflictSegment::Block {
                        ours: std::mem::take(&mut ours),
                        theirs: std::mem::take(&mut theirs),
                        base: has_base.then(|| std::mem::take(&mut base)),
                        ours_label: std::mem::take(&mut ours_label),
                        theirs_label: label.to_string(),
                    });
                    base.clear();
                    state = State::Text;
                } else {
                    theirs.push_str(line);
                }
            }
        }
    }
    if state != State::Text {
        return Err(malformed());
    }
    if !plain.is_empty() {
        segs.push(ConflictSegment::Text { text: plain });
    }
    Ok(segs)
}

/// Rebuild the file from segments, applying one resolution per block in order.
pub fn resolve(segs: &[ConflictSegment], choices: &[Resolution]) -> AppResult<String> {
    let blocks = segs
        .iter()
        .filter(|s| matches!(s, ConflictSegment::Block { .. }))
        .count();
    if blocks != choices.len() {
        return Err(AppError::Conflict(format!(
            "the file changed since it was shown ({blocks} conflicts now, {} resolutions given)",
            choices.len()
        )));
    }
    let mut out = String::new();
    let mut next = choices.iter();
    for s in segs {
        match s {
            ConflictSegment::Text { text } => out.push_str(text),
            ConflictSegment::Block { ours, theirs, base, .. } => match next.next().expect("counted above") {
                Resolution::Ours => out.push_str(ours),
                Resolution::Theirs => out.push_str(theirs),
                Resolution::Both => {
                    out.push_str(ours);
                    out.push_str(theirs);
                }
                Resolution::Base => out.push_str(
                    base.as_deref()
                        .ok_or_else(|| AppError::InvalidArgument("this conflict has no base section".into()))?,
                ),
            },
        }
    }
    Ok(out)
}

impl Repo {
    fn require_conflicted(&self, path: &str) -> AppResult<String> {
        check_arg("path", path)?;
        let s = self.status()?;
        let e = s
            .entries
            .iter()
            .find(|e| e.path == path && e.staged == Some(ChangeKind::Conflicted))
            .ok_or_else(|| AppError::InvalidArgument(format!("{path} is not in conflict")))?;
        Ok(e.xy.clone())
    }

    /// Parse the conflict markers of an unmerged text file.
    pub fn conflict_file(&self, path: &str) -> AppResult<ConflictFile> {
        self.require_conflicted(path)?;
        let bytes = std::fs::read(self.root.join(path))
            .map_err(|e| AppError::InvalidArgument(format!("cannot read {path}: {e}")))?;
        let text = String::from_utf8(bytes)
            .map_err(|_| AppError::InvalidArgument("file is not valid UTF-8; resolve it with ours/theirs".into()))?;
        Ok(ConflictFile {
            path: path.to_string(),
            segments: parse(&text)?,
        })
    }

    /// Settle every block, write the file and stage it.
    pub fn resolve_conflict(&self, path: &str, choices: &[Resolution]) -> AppResult<()> {
        let file = self.conflict_file(path)?;
        let merged = resolve(&file.segments, choices)?;
        std::fs::write(self.root.join(path), merged)
            .map_err(|e| AppError::Unknown(format!("cannot write {path}: {e}")))?;
        self.git.write(&self.root, ["add", "--", path]).map(|_| ())
    }

    /// Take one side of the whole file (`ours` or `theirs`) and stage it.
    pub fn resolve_conflict_side(&self, path: &str, side: &str) -> AppResult<()> {
        self.require_conflicted(path)?;
        let flag = match side {
            "ours" => "--ours",
            "theirs" => "--theirs",
            other => return Err(AppError::InvalidArgument(format!("unknown side: {other}"))),
        };
        self.git.write(&self.root, ["checkout", flag, "--", path])?;
        self.git.write(&self.root, ["add", "--", path]).map(|_| ())
    }

    /// Modify/delete conflicts: keep the surviving file (`git add`) or accept the deletion (`git rm`).
    pub fn resolve_deleted(&self, path: &str, keep: bool) -> AppResult<()> {
        self.require_conflicted(path)?;
        let cmd = if keep { "add" } else { "rm" };
        self.git.write(&self.root, [cmd, "--", path]).map(|_| ())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ConflictSegment::*;

    const TWO_WAY: &str = "top\n<<<<<<< HEAD\nours\n=======\ntheirs\n>>>>>>> feat\nbottom\n";

    #[test]
    fn parses_two_way_block() {
        let s = parse(TWO_WAY).unwrap();
        assert_eq!(s.len(), 3);
        assert_eq!(
            s[1],
            Block {
                ours: "ours\n".into(),
                theirs: "theirs\n".into(),
                base: None,
                ours_label: "HEAD".into(),
                theirs_label: "feat".into()
            }
        );
    }

    #[test]
    fn parses_diff3_base_and_crlf() {
        let s = parse("<<<<<<< HEAD\r\na\r\n||||||| base\r\nb\r\n=======\r\nc\r\n>>>>>>> x\r\n").unwrap();
        let Block { base, ours, .. } = &s[0] else { panic!() };
        assert_eq!(base.as_deref(), Some("b\r\n"));
        assert_eq!(ours, "a\r\n");
    }

    #[test]
    fn resolutions_rebuild_the_file() {
        let s = parse(TWO_WAY).unwrap();
        assert_eq!(resolve(&s, &[Resolution::Ours]).unwrap(), "top\nours\nbottom\n");
        assert_eq!(resolve(&s, &[Resolution::Theirs]).unwrap(), "top\ntheirs\nbottom\n");
        assert_eq!(resolve(&s, &[Resolution::Both]).unwrap(), "top\nours\ntheirs\nbottom\n");
        assert!(resolve(&s, &[Resolution::Base]).is_err(), "no diff3 base");
        assert!(matches!(resolve(&s, &[]), Err(AppError::Conflict(_))));
    }

    #[test]
    fn lookalike_lines_outside_blocks_are_text() {
        let s = parse("=======\n>>>>>>> not a block\n<<<<<<<<< 8 chars\n").unwrap();
        assert_eq!(s.len(), 1);
        assert!(matches!(s[0], Text { .. }));
    }

    #[test]
    fn unterminated_block_is_an_error() {
        assert!(parse("<<<<<<< HEAD\na\n=======\nb\n").is_err());
    }
}
