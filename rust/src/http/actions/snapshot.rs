//! `/api/snapshot/export` and `/api/snapshot/import` — v1
//! `SnapshotExportAction`, `SnapshotImportAction`. Both POST-only, both
//! `_post_may_create = false`, both cookie-only.

use crate::dto::request::snapshot::SnapshotExportRequest;
use crate::dto::response::snapshot::SnapshotImportResult;
use crate::http::envelope::NotBuilt;
use laravel::prelude::*;

/// `POST /api/snapshot/export/{id?}` — v1 `SnapshotExportAction.post`, body
/// `SnapshotExportRequest`. Documented with no DTO: v1 answers `204` or a file
/// stream, not an envelope.
pub async fn export(
    Params(_id): Params<Option<String>>,
    Valid(_body): Valid<SnapshotExportRequest>,
) -> NotBuilt<()> {
    NotBuilt::new("POST /api/snapshot/export")
}

/// `POST /api/snapshot/import/{id?}` — v1 `SnapshotImportAction.post`. v1 reads
/// the uploaded archive from `request.files`, so the body arrives as
/// `multipart/form-data` and the `Request` is taken last. `SnapshotImportResult`.
pub async fn import(
    Params(_id): Params<Option<String>>,
    _request: Request,
) -> NotBuilt<SnapshotImportResult> {
    NotBuilt::new("POST /api/snapshot/import")
}
