use std::marker::PhantomData;

use laravel::prelude::*;
use serde::Serialize;
use serde_json::{Value, json};

#[derive(Debug, Clone, Serialize)]
pub struct Pagination {
    pub page: u32,
    pub limit: u32,
    pub total: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct Envelope {
    pub success: bool,
    pub result: Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pagination: Option<Pagination>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

impl Envelope {
    pub fn build(
        success: bool,
        result: Value,
        pagination: Option<Pagination>,
        error: Option<String>,
        reason: Option<String>,
    ) -> Self {
        Self {
            success,
            result,
            pagination,
            error,
            reason,
        }
    }

    pub fn single<T: Serialize>(value: &T) -> Self {
        Self::build(true, json!(value), None, None, None)
    }

    pub fn listing<T: Serialize>(items: &[T], page: u32, limit: u32, total: u64) -> Self {
        Self::build(
            true,
            json!(items),
            Some(Pagination { page, limit, total }),
            None,
            None,
        )
    }

    pub fn failure(message: impl Into<String>, reason: Option<String>) -> Self {
        Self::build(false, json!([]), None, Some(message.into()), reason)
    }
}

pub struct NotBuilt<T> {
    route: &'static str,
    _shape: PhantomData<fn() -> T>,
}

impl<T> NotBuilt<T> {
    pub const fn new(route: &'static str) -> Self {
        Self {
            route,
            _shape: PhantomData,
        }
    }

    pub const fn route(&self) -> &'static str {
        self.route
    }
}

impl<T: Serialize> IntoResponse for NotBuilt<T> {
    fn into_response(self) -> Response {
        (
            StatusCode::NOT_IMPLEMENTED,
            Json(Envelope::failure(
                format!("{} is not implemented yet", self.route),
                None,
            )),
        )
            .into_response()
    }
}

pub async fn method_not_allowed() -> MethodNotAllowed {
    MethodNotAllowed
}

pub struct MethodNotAllowed;

impl IntoResponse for MethodNotAllowed {
    fn into_response(self) -> Response {
        (
            StatusCode::METHOD_NOT_ALLOWED,
            Json(Envelope::failure("Method not allowed", None)),
        )
            .into_response()
    }
}

pub async fn unauthenticated() -> Unauthenticated {
    Unauthenticated
}

pub struct Unauthenticated;

impl IntoResponse for Unauthenticated {
    fn into_response(self) -> Response {
        (
            StatusCode::UNAUTHORIZED,
            Json(json!({ "error": "Authentication required" })),
        )
            .into_response()
    }
}
