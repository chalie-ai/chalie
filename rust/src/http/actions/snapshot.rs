use crate::dto::request::snapshot::SnapshotExportRequest;
use crate::dto::response::snapshot::SnapshotImportResult;
use laravel::http::NoContent;
use laravel::prelude::*;

pub async fn export(
    Params(_id): Params<Option<String>>,
    Valid(_body): Valid<SnapshotExportRequest>,
) -> laravel::Result<NoContent> {
    laravel::abort!(501, "POST /api/snapshot/export is not implemented");
}

pub async fn import(
    Params(_id): Params<Option<String>>,
    _request: Request,
) -> laravel::Result<Json<SnapshotImportResult>> {
    laravel::abort!(501, "POST /api/snapshot/import is not implemented");
}
