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

pub async fn archive(
    Params(_id): Params<Option<String>>,
    Query(_scope): Query<ThreadActionQuery>,
    Valid(_body): Valid<ThreadArchiveChange>,
) -> NotBuilt<ThreadArchive> {
    NotBuilt::new("POST /api/threads/archive")
}

pub async fn batch(
    Params(_id): Params<Option<String>>,
    Query(_query): Query<ThreadBatchQuery>,
) -> NotBuilt<ThreadBatch> {
    NotBuilt::new("GET /api/threads/batch")
}

pub async fn project(
    Params(_id): Params<Option<String>>,
    Query(_scope): Query<ThreadActionQuery>,
    Valid(_body): Valid<ThreadProjectChange>,
) -> NotBuilt<ThreadProject> {
    NotBuilt::new("POST /api/threads/project")
}

pub async fn queue(
    Params(_id): Params<Option<String>>,
    Query(_scope): Query<ThreadActionQuery>,
) -> NotBuilt<ThreadQueue> {
    NotBuilt::new("GET /api/threads/queue")
}

pub async fn read(
    Params(_id): Params<Option<String>>,
    Query(_scope): Query<TurnTargetQuery>,
) -> NotBuilt<ThreadRead> {
    NotBuilt::new("POST /api/threads/read")
}

pub async fn rename(
    Params(_id): Params<Option<String>>,
    Query(_scope): Query<ThreadActionQuery>,
    Valid(_body): Valid<ThreadRenameChange>,
) -> NotBuilt<ThreadRename> {
    NotBuilt::new("POST /api/threads/rename")
}

pub async fn settings_get(
    Params(_id): Params<Option<String>>,
    Query(_scope): Query<ThreadActionQuery>,
) -> NotBuilt<ThreadSettings> {
    NotBuilt::new("GET /api/threads/settings")
}

pub async fn settings_post(
    Params(_id): Params<Option<String>>,
    Query(_scope): Query<ThreadActionQuery>,
    Valid(_body): Valid<ThreadSettingsChange>,
) -> NotBuilt<ThreadSettings> {
    NotBuilt::new("POST /api/threads/settings")
}
