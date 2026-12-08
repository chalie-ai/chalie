#[derive(Debug, Clone)]
#[laravel::input]
#[validate(anyone)]
pub struct ThreadSettingsChange {
    #[validate(required)]
    pub provider_id: i64,
    #[validate(required, one_of("auto", "medium", "high"))]
    pub thinking_level: String,
}

#[derive(Debug, Clone)]
#[laravel::input]
#[validate(anyone)]
pub struct ThreadArchiveChange {
    #[validate(required)]
    pub archived: bool,
}

#[derive(Debug, Clone)]
#[laravel::input]
#[validate(anyone)]
pub struct ThreadRenameChange {
    #[validate(required)]
    pub name: String,
}

#[derive(Debug, Clone)]
#[laravel::input]
#[validate(anyone)]
pub struct ThreadProjectChange {
    pub project_id: Option<i64>,
}

/// v1 tip `api/request/thread_settings.py:51-58`: the blank check is the
/// handler's, not a validator — a shape error is 422, an empty message is a
/// refusal the front end can show (400).
#[derive(Debug, Clone)]
#[laravel::input]
#[validate(anyone)]
pub struct ThreadQueueEditChange {
    pub message: String,
}
