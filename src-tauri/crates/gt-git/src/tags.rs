use crate::repo::{check_arg, Repo};
use gt_core::{AppResult, TagEntry};

const FORMAT: &str =
    "--format=%(refname:short)%1f%(*objectname)%1f%(objectname)%1f%(objecttype)%1f%(contents:subject)";

pub fn parse(raw: &str) -> Vec<TagEntry> {
    raw.lines()
        .filter_map(|line| {
            let f: Vec<&str> = line.split('\x1f').collect();
            if f.len() < 5 {
                return None;
            }
            // `%(*objectname)` is the peeled commit for annotated tags, empty for lightweight ones.
            let annotated = f[3] == "tag";
            let oid = if f[1].is_empty() { f[2] } else { f[1] };
            Some(TagEntry {
                name: f[0].to_string(),
                oid: oid.to_string(),
                annotated,
                subject: f[4].to_string(),
            })
        })
        .collect()
}

impl Repo {
    pub fn tags(&self) -> AppResult<Vec<TagEntry>> {
        let out = self
            .git
            .read(&self.root, ["for-each-ref", "--sort=-creatordate", FORMAT, "refs/tags"])?;
        Ok(parse(&out.stdout_str()))
    }

    /// Lightweight tag, or an annotated one when `message` is non-empty.
    pub fn create_tag(&self, name: &str, target: Option<&str>, message: &str) -> AppResult<()> {
        check_arg("tag", name)?;
        let mut args = vec!["tag".to_string()];
        if !message.trim().is_empty() {
            args.extend(["-a".into(), "-m".into(), message.trim().to_string()]);
        }
        args.push(name.to_string());
        if let Some(t) = target {
            check_arg("target", t)?;
            args.push(t.to_string());
        }
        self.git.write(&self.root, args).map(|_| ())
    }

    pub fn delete_tag(&self, name: &str) -> AppResult<()> {
        check_arg("tag", name)?;
        self.git.write(&self.root, ["tag", "-d", name]).map(|_| ())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn annotated_tags_use_peeled_commit() {
        let v = parse("v1\x1fcccc\x1ftttt\x1ftag\x1frelease\nv0\x1f\x1faaaa\x1fcommit\x1fold\n");
        assert!(v[0].annotated && v[0].oid == "cccc");
        assert!(!v[1].annotated && v[1].oid == "aaaa");
    }
}
