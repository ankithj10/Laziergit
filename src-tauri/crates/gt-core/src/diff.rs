use serde::Serialize;
use ts_rs::TS;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export, export_to = "../../../src/lib/ipc/bindings/")]
pub enum LineKind {
    Context,
    Add,
    Del,
    /// "\ No newline at end of file"
    Meta,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export, export_to = "../../../src/lib/ipc/bindings/")]
pub struct DiffLine {
    pub kind: LineKind,
    pub old_no: Option<u32>,
    pub new_no: Option<u32>,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export, export_to = "../../../src/lib/ipc/bindings/")]
pub struct Hunk {
    pub header: String,
    pub lines: Vec<DiffLine>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, TS)]
#[ts(export, export_to = "../../../src/lib/ipc/bindings/")]
pub struct FileDiff {
    pub path: String,
    pub binary: bool,
    /// Output was cut at the line cap.
    pub truncated: bool,
    pub hunks: Vec<Hunk>,
}

/// Presentation controls for a diff request.
#[derive(Debug, Clone, serde::Deserialize, TS)]
#[ts(export, export_to = "../../../src/lib/ipc/bindings/")]
pub struct DiffOptions {
    /// Lines of context around each change (clamped to 0..=MAX_CONTEXT).
    pub context: u32,
    pub ignore_whitespace: bool,
}

impl DiffOptions {
    pub const MAX_CONTEXT: u32 = 100;
}

impl Default for DiffOptions {
    fn default() -> Self {
        DiffOptions {
            context: 3,
            ignore_whitespace: false,
        }
    }
}

/// Which side of the repository a diff compares.
#[derive(Debug, Clone, serde::Deserialize, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[ts(export, export_to = "../../../src/lib/ipc/bindings/")]
pub enum DiffSpec {
    Unstaged {
        path: String,
    },
    Staged {
        path: String,
    },
    Commit {
        oid: String,
        path: String,
    },
    /// Direct tree-to-tree diff of two refs.
    Compare {
        from: String,
        to: String,
        path: String,
    },
}

/// Lines chosen within one hunk, addressed the way the UI shows them: the hunk header text plus
/// indices into that hunk's lines. The header doubles as a staleness check.
#[derive(Debug, Clone, serde::Deserialize, TS)]
#[ts(export, export_to = "../../../src/lib/ipc/bindings/")]
pub struct HunkSelection {
    pub header: String,
    pub lines: Vec<u32>,
}
