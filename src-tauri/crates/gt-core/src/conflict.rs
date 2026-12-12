use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// A file with conflict markers split into plain text and conflicting blocks.
/// Text keeps its original line endings, so rejoining all segments reproduces the file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[ts(export, export_to = "../../../src/lib/ipc/bindings/")]
pub enum ConflictSegment {
    Text {
        text: String,
    },
    Block {
        ours: String,
        theirs: String,
        /// Present only for diff3-style markers (`merge.conflictStyle`).
        base: Option<String>,
        ours_label: String,
        theirs_label: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export, export_to = "../../../src/lib/ipc/bindings/")]
pub struct ConflictFile {
    pub path: String,
    pub segments: Vec<ConflictSegment>,
}

/// How to settle one conflicting block.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export, export_to = "../../../src/lib/ipc/bindings/")]
pub enum Resolution {
    Ours,
    Theirs,
    /// Ours followed by theirs.
    Both,
    Base,
}
