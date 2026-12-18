//! Layered settings files. Lowest to highest precedence: the user's `lazier-git.toml` in the app config dir,
//! `.lazier-git.toml` in each directory above the repository (outermost first), then `<repo>/.git/lazier-git.toml`.
//!
//! Only plain UI preferences are read. Nothing here can run a program (custom commands have their own trust
//! model), and the files inside the working tree are never read, so cloning a repository cannot change settings.
//! Values are checked again by the webview before use; this layer drops unknown keys and wrongly typed values.

use std::path::{Path, PathBuf};

use serde::Serialize;
use serde_json::{Map, Value};

const MAX_FILE: u64 = 64 * 1024;
const MAX_PARENTS: usize = 16;

#[derive(Debug, Default, Serialize, PartialEq)]
pub struct ConfigLayers {
    /// Merged settings, keyed like the webview's settings object.
    pub values: Map<String, Value>,
    /// Files that contributed, lowest precedence first.
    pub sources: Vec<String>,
    /// Files that could not be used, with the reason.
    pub errors: Vec<String>,
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Str,
    Bool,
    Int,
    Table,
    Array,
}

const KEYS: &[(&str, Kind)] = &[
    ("theme", Kind::Str),
    ("diffContext", Kind::Int),
    ("diffIgnoreWhitespace", Kind::Bool),
    ("showCommandLog", Kind::Bool),
    ("diffMode", Kind::Str),
    ("wordDiff", Kind::Bool),
    ("layout", Kind::Str),
    ("density", Kind::Str),
    ("sidebar", Kind::Str),
    ("sidebarWidth", Kind::Int),
    ("editor", Kind::Str),
    ("showPrState", Kind::Bool),
    ("aiCommit", Kind::Bool),
    ("aiProvider", Kind::Str),
    ("autoFetch", Kind::Bool),
    ("autoFetchAllTabs", Kind::Bool),
    ("autoFetchInterval", Kind::Int),
    ("themeColors", Kind::Table),
    ("authorColors", Kind::Table),
    ("branchColors", Kind::Array),
];

fn kind_of(v: &Value) -> Option<Kind> {
    Some(match v {
        Value::String(_) => Kind::Str,
        Value::Bool(_) => Kind::Bool,
        Value::Number(n) if n.is_i64() => Kind::Int,
        Value::Object(_) => Kind::Table,
        Value::Array(_) => Kind::Array,
        _ => return None,
    })
}

/// Parse one file's text into the whitelisted, correctly typed keys. Unknown or mistyped keys are reported.
pub fn parse_layer(text: &str) -> Result<(Map<String, Value>, Vec<String>), String> {
    let table: toml::Table = text.parse().map_err(|e: toml::de::Error| e.message().to_string())?;
    let json = serde_json::to_value(table).map_err(|e| e.to_string())?;
    let Value::Object(obj) = json else {
        return Ok((Map::new(), vec![]));
    };
    let mut out = Map::new();
    let mut warnings = Vec::new();
    for (k, v) in obj {
        match KEYS.iter().find(|(name, _)| *name == k) {
            None => warnings.push(format!("unknown key `{k}` ignored")),
            Some((_, want)) if kind_of(&v) != Some(*want) => {
                warnings.push(format!("`{k}` has the wrong type, ignored"))
            }
            Some(_) => {
                out.insert(k, v);
            }
        }
    }
    Ok((out, warnings))
}

/// Tables merge key by key; everything else is replaced by the higher layer.
fn merge(into: &mut Map<String, Value>, over: Map<String, Value>) {
    for (k, v) in over {
        match (into.get_mut(&k), v) {
            (Some(Value::Object(a)), Value::Object(b)) => merge(a, b),
            (_, v) => {
                into.insert(k, v);
            }
        }
    }
}

fn read_layer(path: &Path, out: &mut ConfigLayers) {
    let Ok(meta) = std::fs::metadata(path) else { return };
    if !meta.is_file() {
        return;
    }
    let name = path.display().to_string();
    if meta.len() > MAX_FILE {
        out.errors
            .push(format!("{name}: larger than {} KiB, ignored", MAX_FILE / 1024));
        return;
    }
    let text = match std::fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) => {
            out.errors.push(format!("{name}: {e}"));
            return;
        }
    };
    match parse_layer(&text) {
        Ok((values, warnings)) => {
            out.errors.extend(warnings.into_iter().map(|w| format!("{name}: {w}")));
            merge(&mut out.values, values);
            out.sources.push(name);
        }
        Err(e) => out.errors.push(format!("{name}: {e}")),
    }
}

/// Files in precedence order for a repository at `root`.
pub fn layer_paths(global: &Path, root: Option<&Path>) -> Vec<PathBuf> {
    let mut paths = vec![global.to_path_buf()];
    if let Some(root) = root {
        let mut parents: Vec<PathBuf> = root
            .ancestors()
            .skip(1)
            .take(MAX_PARENTS)
            .map(|d| d.join(".lazier-git.toml"))
            .collect();
        parents.reverse();
        paths.extend(parents);
        let git = root.join(".git");
        if git.is_dir() {
            paths.push(git.join("lazier-git.toml"));
        }
    }
    paths
}

pub fn load(global: &Path, root: Option<&Path>) -> ConfigLayers {
    let mut out = ConfigLayers::default();
    for p in layer_paths(global, root) {
        read_layer(&p, &mut out);
    }
    out
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Scope {
    User,
    Repo,
}

impl Scope {
    pub fn parse(s: &str) -> Option<Scope> {
        match s {
            "user" => Some(Scope::User),
            "repo" => Some(Scope::Repo),
            _ => None,
        }
    }
}

fn target(global: &Path, root: Option<&Path>, scope: Scope) -> Result<PathBuf, String> {
    match scope {
        Scope::User => Ok(global.to_path_buf()),
        Scope::Repo => {
            let git = root.ok_or("open a repository first")?.join(".git");
            if git.is_dir() {
                Ok(git.join("lazier-git.toml"))
            } else {
                Err("this repository has no .git directory to hold settings".into())
            }
        }
    }
}

/// Write the given settings to one layer's file, replacing it. Unknown or mistyped keys are refused.
pub fn save(global: &Path, root: Option<&Path>, scope: Scope, values: &Map<String, Value>) -> Result<PathBuf, String> {
    for (k, v) in values {
        match KEYS.iter().find(|(name, _)| name == k) {
            None => return Err(format!("unknown setting `{k}`")),
            Some((_, want)) if kind_of(v) != Some(*want) => return Err(format!("`{k}` has the wrong type")),
            Some(_) => {}
        }
    }
    let path = target(global, root, scope)?;
    let table = toml::Value::try_from(values).map_err(|e| e.to_string())?;
    let text = format!(
        "# Written by LazierGit. See the lazier-git.schema.json for the keys.
{}",
        toml::to_string(&table).map_err(|e| e.to_string())?
    );
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let tmp = path.with_extension("toml.tmp");
    std::fs::write(&tmp, text).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, &path).map_err(|e| e.to_string())?;
    Ok(path)
}

/// Delete one layer's file; a missing file is fine.
pub fn remove(global: &Path, root: Option<&Path>, scope: Scope) -> Result<(), String> {
    match std::fs::remove_file(target(global, root, scope)?) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn save_round_trips_and_refuses_bad_keys() {
        let d = std::env::temp_dir().join(format!("lazier-git-cfgw-{}", std::process::id()));
        std::fs::create_dir_all(d.join("repo").join(".git")).unwrap();
        let g = d.join("lazier-git.toml");
        let mut m = Map::new();
        m.insert(
            "branchColors".into(),
            serde_json::json!([{ "pattern": "feat/*", "color": "#fff" }]),
        );
        m.insert("themeColors".into(), serde_json::json!({ "accent": "#123456" }));
        m.insert("theme".into(), "dark".into());
        save(&g, None, Scope::User, &m).unwrap();
        assert_eq!(load(&g, None).values, m);
        m.insert("run".into(), "x".into());
        assert!(save(&g, None, Scope::User, &m).is_err());
        assert!(save(&g, None, Scope::Repo, &Map::new()).is_err());
        save(&g, Some(&d.join("repo")), Scope::Repo, &Map::new()).unwrap();
        assert!(d.join("repo").join(".git").join("lazier-git.toml").exists());
        remove(&g, None, Scope::User).unwrap();
        remove(&g, None, Scope::User).unwrap();
        assert!(!g.exists());
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn keeps_known_typed_keys_and_reports_the_rest() {
        let (v, w) = parse_layer("theme = \"dark\"\nsidebarWidth = 300\nwordDiff = \"yes\"\nrun = \"rm\"\n[themeColors]\naccent = \"#fff\"\n").unwrap();
        assert_eq!(v["theme"], "dark");
        assert_eq!(v["sidebarWidth"], 300);
        assert!(!v.contains_key("wordDiff") && !v.contains_key("run"));
        assert!(v["themeColors"].is_object());
        assert_eq!(w.len(), 2);
    }

    #[test]
    fn syntax_errors_are_errors() {
        assert!(parse_layer("theme = ").is_err());
    }

    #[test]
    fn higher_layers_win_and_tables_merge() {
        let mut a = parse_layer("theme = \"dark\"\n[themeColors]\na = \"1\"\nb = \"2\"\n")
            .unwrap()
            .0;
        merge(
            &mut a,
            parse_layer("theme = \"light\"\n[themeColors]\nb = \"3\"\n").unwrap().0,
        );
        assert_eq!(a["theme"], "light");
        assert_eq!(a["themeColors"]["a"], "1");
        assert_eq!(a["themeColors"]["b"], "3");
    }

    #[test]
    fn loads_in_precedence_order_and_never_reads_the_working_tree() {
        let d = std::env::temp_dir().join(format!("lazier-git-cfg-{}", std::process::id()));
        let repo = d.join("work").join("repo");
        std::fs::create_dir_all(repo.join(".git")).unwrap();
        std::fs::write(d.join("global.toml"), "theme = \"dark\"\ndensity = \"compact\"\n").unwrap();
        std::fs::write(
            d.join("work").join(".lazier-git.toml"),
            "density = \"comfortable\"\nlayout = \"portrait\"\n",
        )
        .unwrap();
        std::fs::write(repo.join(".git").join("lazier-git.toml"), "layout = \"landscape\"\n").unwrap();
        std::fs::write(repo.join(".lazier-git.toml"), "theme = \"light\"\n").unwrap();
        let l = load(&d.join("global.toml"), Some(&repo));
        assert_eq!(l.values["theme"], "dark");
        assert_eq!(l.values["density"], "comfortable");
        assert_eq!(l.values["layout"], "landscape");
        assert_eq!(l.sources.len(), 3);
        std::fs::remove_dir_all(&d).ok();
    }
}
