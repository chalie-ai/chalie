use crate::dto::request::snapshot::SnapshotExportRequest;
use crate::dto::response::snapshot::SnapshotImportResult;
use crate::http::envelope::NotBuilt;
use laravel::prelude::*;

pub async fn export(
    Params(_id): Params<Option<String>>,
    Valid(_body): Valid<SnapshotExportRequest>,
) -> NotBuilt<()> {
    NotBuilt::new("POST /api/snapshot/export")
}

pub async fn import(
    Params(_id): Params<Option<String>>,
    _request: Request,
) -> NotBuilt<SnapshotImportResult> {
    NotBuilt::new("POST /api/snapshot/import")
}
