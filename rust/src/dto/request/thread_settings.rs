//! v1: `backend/api/request/thread_settings.py` — pass 1B shape only, no behaviour.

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
