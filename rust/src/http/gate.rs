use laravel::auth::Authenticate;
use laravel::http::MiddlewareGroup;

pub fn gated() -> MiddlewareGroup {
    MiddlewareGroup::new().with(Authenticate)
}
