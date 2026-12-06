//! `/api/files/preview` — v1 `FilesPreview` (`actions/files/preview.py`).
//!
//! The one controller with `id_converter = "path"`: the id is a path relative to
//! the documents root and contains slashes, so v1 mounts a `<path:id>` converter.
//! The Rust rule is `/api/files/preview/{*path}`, plus the id-less sentinel rule
//! `/api/files/preview` — v1 sends that one the sentinel `-1`, and the handler
//! answers `404 "Not found"` for it.
//!
//! NOT an envelope response: v1 answers `send_file` with a guessed mime type and
//! a `Content-Security-Policy: sandbox` header (`preview.py:57-61`), so a client
//! reading `{success, result}` here would be wrong. `File` is the framework
//! equivalent and belongs to the tranche that implements the body.

use crate::http::envelope::NotBuilt;
use laravel::prelude::*;

/// `GET /api/files/preview/{*path}` — v1 `FilesPreview.get`.
pub async fn preview(Params(_path): Params<String>) -> NotBuilt<()> {
    NotBuilt::new("GET /api/files/preview/{*path}")
}

/// `GET /api/files/preview` — the sentinel id route; v1 always `404`s it.
pub async fn preview_root() -> NotBuilt<()> {
    NotBuilt::new("GET /api/files/preview")
}
