//! v1: `backend/api/dto/attachment.py` — pass 1B shape only, no behaviour.

use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
pub struct Attachment {
    pub filename: String,
    pub mime_type: String,
    pub is_image: bool,
    pub url: String,
}
