use crate::http::envelope::NotBuilt;
use laravel::prelude::*;

pub async fn preview(Params(_path): Params<String>) -> NotBuilt<()> {
    NotBuilt::new("GET /api/files/preview/{*path}")
}

pub async fn preview_root() -> NotBuilt<()> {
    NotBuilt::new("GET /api/files/preview")
}
