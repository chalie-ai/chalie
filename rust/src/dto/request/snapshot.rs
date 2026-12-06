//! v1: `backend/api/request/snapshot.py` — pass 1B shape only, no behaviour.

#[derive(Debug, Clone)]
#[laravel::input]
#[validate(anyone)]
pub struct SnapshotExportRequest {
    pub password: Option<String>,
}
