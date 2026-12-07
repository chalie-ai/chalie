use laravel::prelude::*;

pub async fn preview(Params(_path): Params<String>) -> laravel::Result<Response> {
    laravel::abort!(501, "GET /api/files/preview/{{*path}} is not implemented");
}

pub async fn preview_root() -> laravel::Result<Response> {
    laravel::abort!(501, "GET /api/files/preview is not implemented");
}
