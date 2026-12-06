use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
pub struct SnapshotImportResult {
    pub restarting: bool,
}
