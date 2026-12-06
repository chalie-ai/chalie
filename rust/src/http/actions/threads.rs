//! `/api/threads/*` — the seven thread actions of v1's table: `ThreadsArchive`,
//! `ThreadsBatch`, `ThreadsProject`, `ThreadsQueue`, `ThreadsRead`,
//! `ThreadsRename`, `ThreadsSettings`. All cookie-only, all `id_type = int`.
//!
//! Every one of them resolves a thread scope from the query string
//! (`api/thread_scope.py`): `?type=` for archive, batch, project, queue, rename
//! and settings; `?type=` or `?channel=` for the single-turn read.

use crate::dto::query::threads::{ThreadActionQuery, ThreadBatchQuery, TurnTargetQuery};
use crate::dto::request::thread_settings::{
    ThreadArchiveChange, ThreadProjectChange, ThreadRenameChange, ThreadSettingsChange,
};
use crate::dto::response::threads::{
    ThreadArchive, ThreadBatch, ThreadProject, ThreadQueue, ThreadRead, ThreadRename,
    ThreadSettings,
};
use crate::http::envelope::NotBuilt;
use laravel::prelude::*;

/// `POST /api/threads/archive/{id?}` — v1 `ThreadsArchive.post`, body
/// `ThreadArchiveChange`, `ThreadArchive`; `409` when already archived.
pub async fn archive(
    Params(_id): Params<Option<String>>,
    Query(_scope): Query<ThreadActionQuery>,
    Valid(_body): Valid<ThreadArchiveChange>,
) -> NotBuilt<ThreadArchive> {
    NotBuilt::new("POST /api/threads/archive")
}

/// `GET /api/threads/batch/{id?}` — v1 `ThreadsBatch.get`, `ThreadBatch`, reading
/// the turn ids off `?id[]`.
pub async fn batch(
    Params(_id): Params<Option<String>>,
    Query(_query): Query<ThreadBatchQuery>,
) -> NotBuilt<ThreadBatch> {
    NotBuilt::new("GET /api/threads/batch")
}

/// `POST /api/threads/project/{id?}` — v1 `ThreadsProject.post`, body
/// `ThreadProjectChange`, `ThreadProject`.
pub async fn project(
    Params(_id): Params<Option<String>>,
    Query(_scope): Query<ThreadActionQuery>,
    Valid(_body): Valid<ThreadProjectChange>,
) -> NotBuilt<ThreadProject> {
    NotBuilt::new("POST /api/threads/project")
}

/// `GET /api/threads/queue/{id?}` — v1 `ThreadsQueue.get`, `ThreadQueue`; an
/// empty queue is a 200 with an empty list, not a 404.
pub async fn queue(
    Params(_id): Params<Option<String>>,
    Query(_scope): Query<ThreadActionQuery>,
) -> NotBuilt<ThreadQueue> {
    NotBuilt::new("GET /api/threads/queue")
}

/// `POST /api/threads/read/{id?}` — v1 `ThreadsRead.post`. No request DTO — the
/// turn in the path is the whole request — but the route may be addressed by
/// `channel` instead of `type`. `ThreadRead`.
pub async fn read(
    Params(_id): Params<Option<String>>,
    Query(_scope): Query<TurnTargetQuery>,
) -> NotBuilt<ThreadRead> {
    NotBuilt::new("POST /api/threads/read")
}

/// `POST /api/threads/rename/{id?}` — v1 `ThreadsRename.post`, body
/// `ThreadRenameChange`, `ThreadRename`; `404` unknown turn, `409` archived.
pub async fn rename(
    Params(_id): Params<Option<String>>,
    Query(_scope): Query<ThreadActionQuery>,
    Valid(_body): Valid<ThreadRenameChange>,
) -> NotBuilt<ThreadRename> {
    NotBuilt::new("POST /api/threads/rename")
}

/// `GET /api/threads/settings/{id?}` — v1 `ThreadsSettings.get`,
/// `ThreadSettings`.
pub async fn settings_get(
    Params(_id): Params<Option<String>>,
    Query(_scope): Query<ThreadActionQuery>,
) -> NotBuilt<ThreadSettings> {
    NotBuilt::new("GET /api/threads/settings")
}

/// `POST /api/threads/settings/{id?}` — v1 `ThreadsSettings.post`, body
/// `ThreadSettingsChange`, `ThreadSettings`; `404 "Thread not found"`.
pub async fn settings_post(
    Params(_id): Params<Option<String>>,
    Query(_scope): Query<ThreadActionQuery>,
    Valid(_body): Valid<ThreadSettingsChange>,
) -> NotBuilt<ThreadSettings> {
    NotBuilt::new("POST /api/threads/settings")
}
