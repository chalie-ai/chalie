//! v1: `backend/api/response/snapshot.py` — pass 1B shape only, no behaviour.

use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
pub struct SnapshotImportResult {
    pub restarting: bool,
}
