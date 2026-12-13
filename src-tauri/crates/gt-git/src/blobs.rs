//! File contents on both sides of a diff, for binary files: sizes always, and image previews as
//! `data:` URLs so the webview never needs filesystem access.

use crate::repo::{check_arg, Repo};
use gt_core::{AppError, AppResult, BlobDiff, DiffSpec};

/// Largest side that is embedded as a preview.
pub const PREVIEW_CAP: u64 = 6 * 1024 * 1024;

pub fn image_mime(path: &str) -> Option<&'static str> {
    let (_, ext) = path.rsplit_once('.')?;
    Some(match ext.to_ascii_lowercase().as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "bmp" => "image/bmp",
        "ico" => "image/x-icon",
        "svg" => "image/svg+xml",
        _ => return None,
    })
}

pub fn base64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for c in data.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        out.push(T[(n >> 18) as usize & 63] as char);
        out.push(T[(n >> 12) as usize & 63] as char);
        out.push(if c.len() > 1 {
            T[(n >> 6) as usize & 63] as char
        } else {
            '='
        });
        out.push(if c.len() > 2 { T[n as usize & 63] as char } else { '=' });
    }
    out
}

/// One side of a diff: a git object (`rev:path`, `:path` for the index), the working tree, or nothing.
enum Side {
    Object(String),
    Worktree,
    Absent,
}

impl Repo {
    fn side_size(&self, side: &Side, path: &str) -> Option<u64> {
        match side {
            Side::Absent => None,
            Side::Worktree => std::fs::metadata(self.root.join(path))
                .ok()
                .filter(|m| m.is_file())
                .map(|m| m.len()),
            Side::Object(obj) => self
                .git
                .read(&self.root, ["cat-file", "-s", obj.as_str()])
                .ok()
                .and_then(|o| o.stdout_str().trim().parse().ok()),
        }
    }

    fn side_bytes(&self, side: &Side, path: &str) -> Option<Vec<u8>> {
        match side {
            Side::Absent => None,
            Side::Worktree => std::fs::read(self.root.join(path)).ok(),
            Side::Object(obj) => self
                .git
                .read(&self.root, ["cat-file", "blob", obj.as_str()])
                .ok()
                .map(|o| o.stdout),
        }
    }

    pub fn blob_diff(&self, spec: &DiffSpec) -> AppResult<BlobDiff> {
        let (old, new, path) = match spec {
            DiffSpec::Unstaged { path } => (Side::Object(format!(":{path}")), Side::Worktree, path),
            DiffSpec::Staged { path } => (
                Side::Object(format!("HEAD:{path}")),
                Side::Object(format!(":{path}")),
                path,
            ),
            DiffSpec::Commit { oid, path } => {
                check_arg("commit", oid)?;
                let has_parent = self
                    .git
                    .read(&self.root, ["rev-parse", "--verify", "--quiet", &format!("{oid}^")])
                    .is_ok();
                let old = if has_parent {
                    Side::Object(format!("{oid}^:{path}"))
                } else {
                    Side::Absent
                };
                (old, Side::Object(format!("{oid}:{path}")), path)
            }
            DiffSpec::Compare { from, to, path } => {
                check_arg("ref", from)?;
                check_arg("ref", to)?;
                (
                    Side::Object(format!("{from}:{path}")),
                    Side::Object(format!("{to}:{path}")),
                    path,
                )
            }
        };
        check_arg("path", path)?;
        let mime = image_mime(path);
        let (old_size, new_size) = (self.side_size(&old, path), self.side_size(&new, path));
        if old_size.is_none() && new_size.is_none() {
            return Err(AppError::InvalidArgument(format!(
                "{path} does not exist on either side"
            )));
        }
        let too_large = old_size.max(new_size).is_some_and(|s| s > PREVIEW_CAP);
        let url = |side: &Side| -> Option<String> {
            let m = mime?;
            if too_large {
                return None;
            }
            let bytes = self.side_bytes(side, path)?;
            Some(format!("data:{m};base64,{}", base64(&bytes)))
        };
        Ok(BlobDiff {
            old: url(&old),
            new: url(&new),
            old_size,
            new_size,
            too_large: mime.is_some() && too_large,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_matches_the_rfc_vectors() {
        for (i, o) in [
            ("", ""),
            ("f", "Zg=="),
            ("fo", "Zm8="),
            ("foo", "Zm9v"),
            ("foob", "Zm9vYg=="),
            ("fooba", "Zm9vYmE="),
            ("foobar", "Zm9vYmFy"),
        ] {
            assert_eq!(base64(i.as_bytes()), o);
        }
    }

    #[test]
    fn only_known_image_types_get_a_preview() {
        assert_eq!(image_mime("a/B.PNG"), Some("image/png"));
        assert_eq!(image_mime("x.svg"), Some("image/svg+xml"));
        assert_eq!(image_mime("x.exe"), None);
        assert_eq!(image_mime("noext"), None);
    }
}
