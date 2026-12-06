#[derive(Debug, Clone)]
#[laravel::input]
#[validate(anyone)]
pub struct SnapshotExportRequest {
    pub password: Option<String>,
}
