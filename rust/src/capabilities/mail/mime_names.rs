//! The MIME name table — v1 `imap_handler.py:216,251` calls `mimetypes.guess_extension`
//! and `mimetypes.guess_type`, and `attachment_meta`/`extract_attachments` report
//! `p.get_content_type()` from the part itself, so the only names this package needs are
//! the ones a filename carries or an attachment written without one asks for.
//!
//! Python builds its table from `/etc/mime.types` at import, which on macOS is absent:
//! probed at the reference, `guess_type("a.mov")` and `guess_type("a.bin")` are `None`
//! and only the ~400 built-in entries answer. The list below is the part of that set a
//! mail attachment realistically carries, and the two calls that matter are pinned for
//! every entry here. A name outside the list is `None`, exactly as Python reports for an
//! extension it does not know, which is the answer `build_outgoing_message` turns into
//! `application/octet-stream` (`imap_handler.py:252`).

/// `mimetypes.guess_type(name)[0]`, on the lower-cased final extension. Two-stage
/// lookups are what Python does: `.tar.gz` reads as `.gz` first and the `x-tar` answer
/// is what its composite handling returns, so the pair is written out rather than derived.
const TYPES: &[(&str, &str)] = &[
    ("aac", "audio/aac"),
    ("avif", "image/avif"),
    ("bin", "application/octet-stream"),
    ("csv", "text/csv"),
    ("doc", "application/msword"),
    (
        "docx",
        "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
    ),
    ("gif", "image/gif"),
    ("gz", "application/x-tar"),
    ("heic", "image/heic"),
    ("heif", "image/heif"),
    ("htm", "text/html"),
    ("html", "text/html"),
    ("ics", "text/calendar"),
    ("jpeg", "image/jpeg"),
    ("jpg", "image/jpeg"),
    ("json", "application/json"),
    ("m4a", "audio/mp4a-latm"),
    ("m4v", "video/x-m4v"),
    ("mp3", "audio/mpeg"),
    ("mp4", "video/mp4"),
    ("oga", "audio/ogg"),
    ("ogg", "audio/ogg"),
    ("ogv", "video/ogg"),
    ("pdf", "application/pdf"),
    ("png", "image/png"),
    ("ppt", "application/vnd.ms-powerpoint"),
    (
        "pptx",
        "application/vnd.openxmlformats-officedocument.presentationml.presentation",
    ),
    ("ps", "application/postscript"),
    ("rar", "application/vnd.rar"),
    ("rtf", "application/rtf"),
    ("svg", "image/svg+xml"),
    ("tar", "application/x-tar"),
    ("txt", "text/plain"),
    ("vcf", "text/vcard"),
    ("wav", "audio/x-wav"),
    ("webp", "image/webp"),
    ("xls", "application/vnd.ms-excel"),
    (
        "xlsx",
        "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
    ),
    ("xml", "text/xml"),
    ("zip", "application/zip"),
];

/// `mimetypes.guess_extension(mime)`. Python walks its `typesmap` and takes the first
/// extension registered for the name, which is the order its own defaults are declared
/// in — hence `jpg` before `jpeg`, `tar` before `gz`. Measured at the reference, not
/// assumed: `image/jpeg` answers `.jpg`, `application/x-tar` answers `.tar`.
const EXTENSIONS: &[(&str, &str)] = &[
    ("application/json", ".json"),
    ("application/msword", ".doc"),
    ("application/octet-stream", ".bin"),
    ("application/pdf", ".pdf"),
    ("application/postscript", ".ps"),
    ("application/rtf", ".rtf"),
    ("application/vnd.ms-excel", ".xls"),
    ("application/vnd.ms-powerpoint", ".ppt"),
    ("application/vnd.rar", ".rar"),
    (
        "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        ".docx",
    ),
    (
        "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        ".xlsx",
    ),
    (
        "application/vnd.openxmlformats-officedocument.presentationml.presentation",
        ".pptx",
    ),
    ("application/x-tar", ".tar"),
    ("application/xml", ".xml"),
    ("audio/aac", ".aac"),
    ("audio/mp4a-latm", ".m4a"),
    ("audio/mpeg", ".mp3"),
    ("audio/ogg", ".oga"),
    ("audio/x-wav", ".wav"),
    ("image/avif", ".avif"),
    ("image/gif", ".gif"),
    ("image/heic", ".heic"),
    ("image/heif", ".heif"),
    ("image/jpeg", ".jpg"),
    ("image/png", ".png"),
    ("image/svg+xml", ".svg"),
    ("image/webp", ".webp"),
    ("text/calendar", ".ics"),
    ("text/csv", ".csv"),
    ("text/html", ".html"),
    ("text/plain", ".txt"),
    ("text/vcard", ".vcf"),
    ("text/xml", ".xml"),
    ("video/mp4", ".mp4"),
    ("video/ogg", ".ogv"),
    ("video/x-m4v", ".m4v"),
    ("application/zip", ".zip"),
];

/// `mimetypes.guess_type(name)[0]`: the last extension, lower-cased, or `None` when the
/// name has none or this table does not know it.
#[must_use]
pub fn content_type_for(name: &str) -> Option<&'static str> {
    let (_, tail) = name.rsplit_once('.')?;
    TYPES
        .iter()
        .find(|(extension, _)| *extension == tail.to_ascii_lowercase())
        .map(|(_, mime)| *mime)
}

/// `mimetypes.guess_extension(mime)`, or `None` for a name this table does not carry.
#[must_use]
pub fn extension_for(mime: &str) -> Option<&'static str> {
    EXTENSIONS
        .iter()
        .find(|(known, _)| *known == mime)
        .map(|(_, extension)| *extension)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_is_read_by_its_last_extension() {
        assert_eq!(content_type_for("a.png"), Some("image/png"));
        assert_eq!(content_type_for("a.PDF"), Some("application/pdf"));
        assert_eq!(
            content_type_for("a.tar.gz"),
            Some("application/x-tar"),
            "Python reads the composite as a tar, which is what the pair is written for"
        );
    }

    #[test]
    fn a_name_outside_the_table_has_no_type() {
        assert_eq!(content_type_for("a.mov"), None);
        assert_eq!(content_type_for("noext"), None);
        assert_eq!(content_type_for(""), None);
    }

    #[test]
    fn an_extension_for_a_known_type_is_the_one_python_picks_first() {
        assert_eq!(extension_for("image/jpeg"), Some(".jpg"));
        assert_eq!(extension_for("application/x-tar"), Some(".tar"));
        assert_eq!(extension_for("text/plain"), Some(".txt"));
        assert_eq!(extension_for("application/x-unknown"), None);
    }
}
