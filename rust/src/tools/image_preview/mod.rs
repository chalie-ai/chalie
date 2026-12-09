//! v1 `backend/tools/image_preview/` (2 files, 81 lines of substance).
//!
//! The package is the byte sniffer only; the `image_preview` ability that calls it is
//! in the abilities layer (`crate::agent`), and the file copy it authorises is the
//! storage/document-store lane. `sniff_image` is the gate in between: it answers
//! "is this really an image?" and nothing else.

pub mod sniff;

pub use sniff::sniff_image;
