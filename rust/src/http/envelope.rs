//! The one place an outbound body is shaped. v1: `backend/api/response/response.py`.
//!
//! v1's `Response` base exposes exactly three builders — `single`, `listing`,
//! `failure` — and every controller must go through one of them. Their byte
//! shape is reproduced here, including the two details a client can depend on:
//! a failure carries `result: []` (an empty LIST, not null), and `pagination`
//! and `reason` are ABSENT rather than null when they do not apply.
//!
//! PENDING DYLAN — decision 3 says "go RESTful", i.e. drop this envelope and
//! return the bare resource. That is a wire break for every v1 client, and
//! `rust/plan/frontend.md` measures it at roughly 16,000 lines of specs across
//! 60 interface + 6 brain test files. This module is the single point of
//! change: when the ruling lands, only `Envelope::build` and the status codes
//! below move. Do not resolve it here.

use std::marker::PhantomData;

use laravel::prelude::*;
use serde::Serialize;
use serde_json::{Value, json};

/// v1 `Response.listing`'s `pagination` object: `{page, limit, total}`.
#[derive(Debug, Clone, Serialize)]
pub struct Pagination {
    pub page: u32,
    pub limit: u32,
    pub total: u64,
}

/// v1's envelope. Field declaration order IS the wire order.
#[derive(Debug, Clone, Serialize)]
pub struct Envelope {
    pub success: bool,
    /// v1 serialises a resource as an object and a listing as an array; a
    /// failure is always `[]`.
    pub result: Value,
    /// Present only on a listing.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pagination: Option<Pagination>,
    /// Present only on a failure.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// Present only when v1 passed a `reason` to `Response.failure`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

impl Envelope {
    /// THE envelope builder — one function, the three v1 shapes.
    ///
    /// `single`:  `success = true`,  `result = object`,  nothing else.
    /// `listing`: `success = true`,  `result = array`,   `pagination` set.
    /// `failure`: `success = false`, `result = []`,      `error` (+ `reason`).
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

    /// v1 `Response.single()`.
    pub fn single<T: Serialize>(value: &T) -> Self {
        Self::build(true, json!(value), None, None, None)
    }

    /// v1 `Response.listing(items, page, limit, total)`.
    pub fn listing<T: Serialize>(items: &[T], page: u32, limit: u32, total: u64) -> Self {
        Self::build(
            true,
            json!(items),
            Some(Pagination { page, limit, total }),
            None,
            None,
        )
    }

    /// v1 `Response.failure(message, reason)`.
    pub fn failure(message: impl Into<String>, reason: Option<String>) -> Self {
        Self::build(false, json!([]), None, Some(message.into()), reason)
    }
}

/// A mounted route whose behaviour has not been ported yet.
///
/// `T` is the DTO the real implementation will return in `result` — carried as
/// a type parameter so the route table states its success shape even while the
/// body is a stub. Nothing here can accidentally answer 200.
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

    /// v1's message for an unmapped verb, with the route name appended so a
    /// stub is traceable to a line of `routes.rs`.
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

/// v1 `Endpoint.not_allowed()` — the uniform enveloped 405 every generated
/// route falls back to for a verb the controller does not implement.
///
/// Mounted only where v1 registers the verb explicitly (every `PUT`); the
/// router already answers 405 for a path it knows but a method it does not,
/// and only that framework-generated body differs from v1's.
pub async fn method_not_allowed() -> MethodNotAllowed {
    MethodNotAllowed
}

/// The `405 Method Not Allowed` half of v1's contract.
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

/// v1 `auth.py:47` — the body every failed `@require_auth` returns.
///
/// Note it is NOT the envelope: v1's gate bypasses `Response.failure` and
/// emits a bare `{"error": ...}`. Reproduced byte for byte; `rust/src/gate.rs`
/// decides when it is used.
pub async fn unauthenticated() -> Unauthenticated {
    Unauthenticated
}

/// The `401` a guest gets on a gated v1 route.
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
