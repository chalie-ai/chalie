//! Content sniffing for `image_preview` — v1 `backend/tools/image_preview/sniff.py` (81).
//!
//! A security boundary, not a convenience: `image_preview` is an internal tool that
//! bypasses the policy gate on every channel, so this byte check is the only thing
//! between a model-supplied path and a file being copied into the browser-served
//! document store. Magic bytes only, never the extension — a private key renamed
//! `key.png` is rejected — and there is no permissive fallback: anything unrecognised
//! is `None`, and `None` means stop.

/// v1 `_SIGNATURES` (`sniff.py:26-35`) — checked in order, so the weakest signature
/// (the 2-byte BMP) comes last.
const SIGNATURES: &[(&[u8], &str)] = &[
    (b"\x89PNG\r\n\x1a\n", "image/png"),
    (b"\xff\xd8\xff", "image/jpeg"),
    (b"GIF87a", "image/gif"),
    (b"GIF89a", "image/gif"),
    (b"II*\x00", "image/tiff"),
    (b"MM\x00*", "image/tiff"),
    (b"\x00\x00\x01\x00", "image/x-icon"),
    (b"BM", "image/bmp"),
];

/// v1 `_AVIF_BRANDS`/`_HEIF_BRANDS` (`sniff.py:38-42`): the still-image brands of the
/// ISO base-media container, read from its `ftyp` box.
const AVIF_BRANDS: &[&[u8]] = &[b"avif", b"avis"];
const HEIF_BRANDS: &[&[u8]] = &[b"heic", b"heix", b"heim", b"heis", b"mif1", b"msf1"];

/// The container probes that are not a plain prefix match, in v1's order
/// (`sniff.py:70-79`). A table rather than three branches.
type Probe = fn(&[u8]) -> Option<&'static str>;

const PROBES: &[Probe] = &[riff, iso_brand, svg];

/// v1 `sniff_image` (`sniff.py:50-82`): the MIME type of `head`, or `None`.
///
/// `head` is the first 512 bytes in v1 — enough for every signature here, including an
/// SVG prolog. Callers MUST treat `None` as a hard rejection.
#[must_use]
pub fn sniff_image(head: &[u8]) -> Option<&'static str> {
    SIGNATURES
        .iter()
        .find(|(signature, _)| head.starts_with(signature))
        .map(|(_, mime)| *mime)
        .or_else(|| PROBES.iter().find_map(|probe| probe(head)))
}

/// v1 `sniff.py:67-68`: `"RIFF"` at 0, the form type at 8 — WEBP is one of many forms.
fn riff(head: &[u8]) -> Option<&'static str> {
    (head.starts_with(b"RIFF") && head.get(8..12) == Some(b"WEBP")).then_some("image/webp")
}

/// v1 `sniff.py:70-74`: the `ftyp` box at 4, the major brand at 8, lower-cased.
fn iso_brand(head: &[u8]) -> Option<&'static str> {
    if head.get(4..8) != Some(b"ftyp") {
        return None;
    }
    let brand = head.get(8..12)?.to_ascii_lowercase();
    let brand = brand.as_slice();
    AVIF_BRANDS
        .contains(&brand)
        .then_some("image/avif")
        .or_else(|| HEIF_BRANDS.contains(&brand).then_some("image/heic"))
}

/// v1 `sniff.py:76-77`: SVG is markup, not magic bytes — strip the prolog, doctype and
/// comments a real file may carry ahead of its root element, then require an actual
/// `<svg` root. v1 does that with two compiled regexes (`_XML_NOISE`, `_SVG_ROOT`);
/// the crate has no regex dependency, so the same three constructs are skipped by hand
/// (fork 22).
fn svg(head: &[u8]) -> Option<&'static str> {
    let text = String::from_utf8_lossy(head);
    strip_xml_noise(&text)
        .contains("<svg")
        .then_some("image/svg+xml")
}

/// v1 `_XML_NOISE.sub("", …)`: `<?xml … ?>`, `<!-- … -->` and `<!DOCTYPE …>`,
/// case-insensitively, with the prolog and comment spans allowed to span lines.
fn strip_xml_noise(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(open) = rest.find('<') {
        out.push_str(&rest[..open]);
        let tail = &rest[open..];
        let (skip, closing) = if tail.len() >= 5 && tail[..5].eq_ignore_ascii_case("<?xml") {
            (5, "?>")
        } else if tail.len() >= 4 && &tail[..4] == "<!--" {
            (4, "-->")
        } else if tail.len() >= 9 && tail[..9].eq_ignore_ascii_case("<!doctype") {
            (9, ">")
        } else {
            out.push('<');
            rest = &rest[open + 1..];
            continue;
        };
        rest = tail[skip..]
            .split_once(closing)
            .map_or("", |(_, after)| after);
    }
    out.push_str(rest);
    out
}
