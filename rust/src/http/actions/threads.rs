use crate::dto::query::threads::{ThreadActionQuery, ThreadBatchQuery, TurnTargetQuery};
use crate::dto::request::thread_settings::{
    ThreadArchiveChange, ThreadProjectChange, ThreadRenameChange, ThreadSettingsChange,
};
use crate::dto::response::threads::{
    ThreadArchive, ThreadBatch, ThreadProject, ThreadQueue, ThreadRead, ThreadRename,
    ThreadSettings,
};
use laravel::prelude::*;

pub async fn archive(
    Params(_id): Params<Option<String>>,
    Query(_scope): Query<ThreadActionQuery>,
    Valid(_body): Valid<ThreadArchiveChange>,
) -> laravel::Result<Json<ThreadArchive>> {
    laravel::abort!(501, "POST /api/threads/archive is not implemented");
}

pub async fn batch(
    Params(_id): Params<Option<String>>,
    Query(_query): Query<ThreadBatchQuery>,
) -> laravel::Result<Json<ThreadBatch>> {
    laravel::abort!(501, "GET /api/threads/batch is not implemented");
}

pub async fn project(
    Params(_id): Params<Option<String>>,
    Query(_scope): Query<ThreadActionQuery>,
    Valid(_body): Valid<ThreadProjectChange>,
) -> laravel::Result<Json<ThreadProject>> {
    laravel::abort!(501, "POST /api/threads/project is not implemented");
}

pub async fn queue(
    Params(_id): Params<Option<String>>,
    Query(_scope): Query<ThreadActionQuery>,
) -> laravel::Result<Json<ThreadQueue>> {
    laravel::abort!(501, "GET /api/threads/queue is not implemented");
}

pub async fn read(
    Params(_id): Params<Option<String>>,
    Query(_scope): Query<TurnTargetQuery>,
) -> laravel::Result<Json<ThreadRead>> {
    laravel::abort!(501, "POST /api/threads/read is not implemented");
}

pub async fn rename(
    Params(_id): Params<Option<String>>,
    Query(_scope): Query<ThreadActionQuery>,
    Valid(_body): Valid<ThreadRenameChange>,
) -> laravel::Result<Json<ThreadRename>> {
    laravel::abort!(501, "POST /api/threads/rename is not implemented");
}

pub async fn settings_get(
    Params(_id): Params<Option<String>>,
    Query(_scope): Query<ThreadActionQuery>,
) -> laravel::Result<Json<ThreadSettings>> {
    laravel::abort!(501, "GET /api/threads/settings is not implemented");
}

pub async fn settings_post(
    Params(_id): Params<Option<String>>,
    Query(_scope): Query<ThreadActionQuery>,
    Valid(_body): Valid<ThreadSettingsChange>,
) -> laravel::Result<Json<ThreadSettings>> {
    laravel::abort!(501, "POST /api/threads/settings is not implemented");
}
