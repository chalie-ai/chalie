use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
pub struct Attachment {
    pub filename: String,
    pub mime_type: String,
    pub is_image: bool,
    pub url: String,
}
