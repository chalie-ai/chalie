//! `GET /api/files/preview/{*path}` — v1 `api/actions/files/preview.py:33-59`. The
//! handler itself is portable in full: join the request path onto the documents root,
//! `realpath` it, reject anything that escapes that root or is not a file with ONE
//! message ("File not found") so the answer never reveals which, guess the mime
//! (default `application/octet-stream`), and serve inline with
//! `Content-Security-Policy: sandbox` (the comment at `:48-51` is the reason: an SVG
//! opened as a same-origin DOCUMENT would run its script against the session).
//!
//! The missing primitive is the ROOT. v1's is `FileMapperService.get_documents_path()`
//! (`backend/services/file_mapper_service.py:237-239`), anchored at
//! `_CHALIE_ROOT = Path(__file__).resolve().parents[2]` (`:31`) → `<install>/data/documents`;
//! the containment check is `validate_document_path` (`:288-294`). This crate has no
//! install-root concept at all — the only path convention is `$CHALIE_DATABASE`-derived
//! (`src/config/database.rs:8`, `vault.rs:129-152`: key dir and `$CHALIE_VAULT_DIR`
//! beside the SQLite file) and `rust/plan/config-identity.md:15` records the layout as
//! an OPEN decision. Inventing a root here would decide that, so it is reported instead:
//! proposal is one `rest::documents_dir()` — `$CHALIE_DOCUMENTS_DIR`, else the
//! directory beside `$CHALIE_DATABASE` joined with `documents` — which also needs the
//! channel/attachment writers to use the same root (`http/turns.rs:415-436` already
//! emits these URLs).

use laravel::prelude::*;

pub async fn preview(Params(_path): Params<String>) -> laravel::Result<Response> {
    laravel::abort!(501, "GET /api/files/preview/{{*path}} is not implemented");
}

/// The id-less form, now implemented: v1 `FilesPreview.get` opens with
/// `if self.is_create(id): raise NotFoundError("Not found")` (`preview.py:34-35`) — an
/// empty document path is never a file, so this shape is an unconditional 404 and needs
/// no documents root to be answered exactly as v1 answers it.
pub async fn preview_root() -> laravel::Result<Response> {
    laravel::abort!(404, "Not found");
}
