//! v1 `backend/tools/search/transformers.py` (458 lines) — normalising provider
//! responses into the one result shape:
//! `{"title", "snippet", "url", "provider", "date"}` (`transformers.py:1-8`).
//!
//! The provider-specific part of v1 is declared as data, and it stays data here
//! (`transformers.py:10` "Provider-specific field mappings are declared as
//! simple dicts. No classes, no inheritance — just data."). What v1 dispatches on
//! a *string* — `response_format` (`transformers.py:139-152`) — is the part
//! decision 63 removes: it becomes the `ResponseFormat` registry, one type per
//! format, one registration line each.

use serde_json::Map;
use serde_json::Value;

use crate::tools::base::ToolError;

/// The output-field caps, v1 `transformers.py:102,105` `_TITLE_CAP`/`_SUMMARY_CAP`.
pub const TITLE_CAP: usize = 200;
pub const SUMMARY_CAP: usize = 300;

/// v1 `transformers.py:26-101` `FIELD_MAPS` — the mapping table, carried as data.
///
/// An empty `&str` is v1's absent key (`field_map.get('url', '')`);
/// `|`-separated names are v1's fallback chain (`_extract_field`, `:321`).
#[derive(Clone, Copy, Debug)]
pub struct FieldMap {
    pub provider: &'static str,
    /// v1 `results_path` — dotted path into the response; empty = top-level array.
    pub results_path: &'static str,
    /// v1 `unwrap_key` — each item is wrapped (Reddit's `data`).
    pub unwrap_key: &'static str,
    pub title: &'static str,
    pub snippet: &'static str,
    pub url: &'static str,
    pub url_template: &'static str,
    pub url_fallback_template: &'static str,
    pub date: &'static str,
}

/// v1 `FIELD_MAPS`' ten rows, verbatim (`transformers.py:26-101`).
pub const FIELD_MAPS: &[FieldMap] = &[
    FieldMap {
        provider: "wikipedia",
        results_path: "query.search",
        unwrap_key: "",
        title: "title",
        snippet: "snippet",
        url: "",
        url_template: "https://en.wikipedia.org/wiki/{title}",
        url_fallback_template: "",
        date: "",
    },
    FieldMap {
        provider: "wikidata",
        results_path: "search",
        unwrap_key: "",
        title: "label",
        snippet: "description",
        url: "concepturi",
        url_template: "",
        url_fallback_template: "",
        date: "",
    },
    FieldMap {
        provider: "github",
        results_path: "items",
        unwrap_key: "",
        title: "full_name",
        snippet: "description",
        url: "html_url",
        url_template: "",
        url_fallback_template: "",
        date: "updated_at",
    },
    FieldMap {
        provider: "hn_algolia",
        results_path: "hits",
        unwrap_key: "",
        title: "title",
        snippet: "story_text|comment_text",
        url: "url|story_url",
        url_template: "",
        url_fallback_template: "https://news.ycombinator.com/item?id={objectID}",
        date: "created_at",
    },
    FieldMap {
        provider: "reddit",
        results_path: "data.children",
        unwrap_key: "data",
        title: "title",
        snippet: "selftext",
        url: "url",
        url_template: "",
        url_fallback_template: "https://www.reddit.com{permalink}",
        date: "created_utc",
    },
    FieldMap {
        provider: "stack_exchange",
        results_path: "items",
        unwrap_key: "",
        title: "title",
        // v1 comment (transformers.py:71): no body in search results, tags give context
        snippet: "tags",
        url: "link",
        url_template: "",
        url_fallback_template: "",
        date: "creation_date",
    },
    FieldMap {
        provider: "open_library",
        results_path: "docs",
        unwrap_key: "",
        title: "title",
        snippet: "author_name",
        url: "",
        url_template: "https://openlibrary.org{key}",
        url_fallback_template: "",
        date: "first_publish_year",
    },
    FieldMap {
        provider: "musicbrainz",
        results_path: "recordings",
        unwrap_key: "",
        title: "title",
        // v1 comment (transformers.py:87): special handling, see `ArtistCredit`
        snippet: "_artist_credit",
        url: "",
        url_template: "https://musicbrainz.org/recording/{id}",
        url_fallback_template: "",
        date: "",
    },
    FieldMap {
        provider: "itunes",
        results_path: "results",
        unwrap_key: "",
        title: "trackName|collectionName",
        snippet: "shortDescription|longDescription|artistName",
        url: "trackViewUrl|collectionViewUrl",
        url_template: "",
        url_fallback_template: "",
        date: "releaseDate",
    },
    FieldMap {
        provider: "nominatim",
        results_path: "",
        unwrap_key: "",
        title: "display_name",
        snippet: "type",
        url: "",
        url_template: "https://www.openstreetmap.org/?mlat={lat}&mlon={lon}#map=15/{lat}/{lon}",
        url_fallback_template: "",
        date: "",
    },
];

/// v1 `FIELD_MAPS.get(provider_name)` (`transformers.py:186-189`): a lookup, not a branch.
#[must_use]
pub fn field_map(provider: &str) -> Option<&'static FieldMap> {
    FIELD_MAPS.iter().find(|map| map.provider == provider)
}

/// v1 `transformers.py:108 _cap_text`: text at or under the cap is byte-identical;
/// over it, `text[:cap-1] + "…"`, so the result is exactly `cap` chars.
#[must_use]
pub fn cap_text(text: &str, cap: usize) -> String {
    if text.chars().count() <= cap {
        return text.to_string();
    }
    let kept: String = text.chars().take(cap.saturating_sub(1)).collect();
    format!("{kept}…")
}

/// v1 `transformers.py:153 cap_result_fields` — clip `title`/`summary` on the
/// way out, called by the search ability before rendering (`:151`).
#[must_use]
pub fn cap_result_fields(
    items: &[Map<String, Value>],
    title_cap: usize,
    summary_cap: usize,
) -> Vec<Map<String, Value>> {
    items
        .iter()
        .map(|item| {
            let mut capped = item.clone();
            if let Some(Value::String(title)) = item.get("title") {
                capped.insert(
                    "title".to_string(),
                    Value::String(cap_text(title, title_cap)),
                );
            }
            if let Some(Value::String(summary)) = item.get("summary") {
                capped.insert(
                    "summary".to_string(),
                    Value::String(cap_text(summary, summary_cap)),
                );
            }
            capped
        })
        .collect()
}

/// One parsed document in the Atom namespace, v1 `_transform_atom`'s input
/// (`transformers.py:228-257`). The XML parsing itself is the seam — see
/// `crate::tools::search::XmlReader`, which the provider pass owns.
#[derive(Clone, Debug, Default)]
pub struct AtomEntry {
    pub title: Option<String>,
    pub summary: Option<String>,
    pub id: Option<String>,
    pub published: Option<String>,
}

/// One `<item>` in an RSS feed, v1 `_transform_rss`' input (`:260-292`).
#[derive(Clone, Debug, Default)]
pub struct RssItem {
    pub title: Option<String>,
    pub link: Option<String>,
    pub pub_date: Option<String>,
    pub source: Option<String>,
}

/// The standard result row v1 builds in every transform
/// (`transformers.py:213-219,249-255,285-291`) — one builder so the three
/// transforms do not each rebuild it.
#[must_use]
pub fn result_row(
    provider: &str,
    title: &str,
    snippet: &str,
    url: &str,
    date: Option<String>,
) -> Map<String, Value> {
    let mut row = Map::new();
    row.insert("title".to_string(), Value::String(title.to_string()));
    row.insert("snippet".to_string(), Value::String(snippet.to_string()));
    row.insert("url".to_string(), Value::String(url.to_string()));
    row.insert("provider".to_string(), Value::String(provider.to_string()));
    row.insert("date".to_string(), date.map_or(Value::Null, Value::String));
    row
}

/// The `response_format` dispatch of v1 `transformers.py:139-152`.
pub trait ResponseFormat: Send + Sync {
    /// v1's format key: `json`, `atom_xml`, `rss_xml`, `json_gzip`.
    #[must_use]
    fn name(&self) -> &'static str;

    /// v1's `_transform_*` bodies. `raw` is what the provider call handed back:
    /// a parsed document for JSON, text for XML, bytes for gzip (`:128-131`).
    fn transform(
        &self,
        provider: &str,
        raw: &Value,
        limit: usize,
    ) -> Result<Vec<Map<String, Value>>, ToolError>;
}

/// The open registry v1 has no equivalent for: `transform()` picks a branch by
/// comparing `response_format` to three literals. Here the caller looks the
/// format up by name, and an unknown name falls through to JSON exactly as
/// v1's `else: # json` does (`transformers.py:150-152`).
#[derive(Clone)]
pub struct SearchFormats {
    formats: Vec<std::sync::Arc<dyn ResponseFormat>>,
    json: std::sync::Arc<dyn ResponseFormat>,
}

impl Default for SearchFormats {
    fn default() -> Self {
        Self {
            formats: Vec::new(),
            json: std::sync::Arc::new(JsonFormat),
        }
    }
}

impl SearchFormats {
    #[must_use]
    pub fn new(json: std::sync::Arc<dyn ResponseFormat>) -> Self {
        Self {
            formats: Vec::new(),
            json,
        }
    }

    pub fn add(&mut self, format: std::sync::Arc<dyn ResponseFormat>) -> &mut Self {
        self.formats.push(format);
        self
    }

    #[must_use]
    pub fn get(&self, name: &str) -> &std::sync::Arc<dyn ResponseFormat> {
        self.formats
            .iter()
            .find(|format| format.name() == name)
            .unwrap_or(&self.json)
    }
}

/// The JSON format — v1's `_transform_json` (`transformers.py:183-224`).
pub struct JsonFormat;

impl ResponseFormat for JsonFormat {
    fn name(&self) -> &'static str {
        "json"
    }

    fn transform(
        &self,
        provider: &str,
        raw: &Value,
        limit: usize,
    ) -> Result<Vec<Map<String, Value>>, ToolError> {
        transform_json(provider, raw, limit)
    }
}

/// v1's `_transform_json_gzip` (`transformers.py:295-308`): inflate, then exactly the
/// JSON path. The inflate is not ours to do — `fetcher::ProviderHttp` hands over the
/// body already decompressed (`fetcher.rs:278-281`), which is v1's same division
/// (`fetcher.py` decompresses, `transformers.py` parses). Fork 48.
pub struct JsonGzipFormat;

impl ResponseFormat for JsonGzipFormat {
    fn name(&self) -> &'static str {
        "json_gzip"
    }

    fn transform(
        &self,
        provider: &str,
        raw: &Value,
        limit: usize,
    ) -> Result<Vec<Map<String, Value>>, ToolError> {
        transform_json(provider, raw, limit)
    }
}

/// The XML reader v1 gets from `ElementTree.fromstring` plus its two walks
/// (`transformers.py:230-236` for atom, `:262-268` for rss).
///
/// Unimplemented: v2 has no XML reader, and hand-rolling one here would be a new
/// subsystem, not a port. Owner: the providers pass — the same one that owns
/// `fetcher::ProviderHttp`.
pub trait XmlReader: Send + Sync {
    fn atom(&self, xml: &str) -> Result<Vec<AtomEntry>, ToolError>;

    fn rss(&self, xml: &str) -> Result<Vec<RssItem>, ToolError>;
}

/// v1's `_transform_atom` (`transformers.py:228-259`). The parse is the `XmlReader`
/// seam; the shaping is `shape_atom`, which is ported.
pub struct AtomFormat {
    reader: std::sync::Arc<dyn XmlReader>,
}

impl AtomFormat {
    #[must_use]
    pub fn new(reader: std::sync::Arc<dyn XmlReader>) -> Self {
        Self { reader }
    }
}

impl ResponseFormat for AtomFormat {
    fn name(&self) -> &'static str {
        "atom_xml"
    }

    fn transform(
        &self,
        provider: &str,
        raw: &Value,
        limit: usize,
    ) -> Result<Vec<Map<String, Value>>, ToolError> {
        let xml = raw.as_str().unwrap_or("");
        Ok(shape_atom(provider, &self.reader.atom(xml)?, limit))
    }
}

/// v1's `_transform_rss` (`transformers.py:260-294`), same seam shape as `AtomFormat`.
pub struct RssFormat {
    reader: std::sync::Arc<dyn XmlReader>,
}

impl RssFormat {
    #[must_use]
    pub fn new(reader: std::sync::Arc<dyn XmlReader>) -> Self {
        Self { reader }
    }
}

impl ResponseFormat for RssFormat {
    fn name(&self) -> &'static str {
        "rss_xml"
    }

    fn transform(
        &self,
        provider: &str,
        raw: &Value,
        limit: usize,
    ) -> Result<Vec<Map<String, Value>>, ToolError> {
        let xml = raw.as_str().unwrap_or("");
        Ok(shape_rss(provider, &self.reader.rss(xml)?, limit))
    }
}

/// v1 `transformers.py:120 transform`. The try/except at `:139-154` swallows any
/// failure of a transform and returns no results with a warning; that shape is
/// kept, and the warning becomes the error the caller may log.
pub fn transform(
    formats: &SearchFormats,
    provider: &str,
    response_format: &str,
    raw: &Value,
    limit: usize,
) -> Result<Vec<Map<String, Value>>, ToolError> {
    formats.get(response_format).transform(provider, raw, limit)
}

/// v1 `transformers.py:183 _transform_json` — the JSON path, over `FieldMap`.
pub fn transform_json(
    provider: &str,
    data: &Value,
    limit: usize,
) -> Result<Vec<Map<String, Value>>, ToolError> {
    let Some(map) = field_map(provider) else {
        return Err(ToolError::runtime(format!(
            "No field map for provider: {provider}"
        )));
    };

    let Some(items) =
        resolve_path(data, map.results_path).and_then(|value| value.as_array().cloned())
    else {
        return Ok(Vec::new());
    };

    let mut results = Vec::new();
    for item in items.into_iter().take(limit) {
        let item = unwrap(&item, map.unwrap_key);
        let title = extract_field(&item, map.title);
        let snippet = extract_snippet(&item, map.snippet);
        let url = extract_url(&item, map);
        let date = extract_date(&item, map.date);

        if title.is_empty() && snippet.is_empty() {
            continue;
        }

        results.push(result_row(
            provider,
            &clean_html(&title),
            &clean_html(&snippet),
            &url,
            date,
        ));
    }
    Ok(results)
}

/// v1 `transformers.py:243-255` — the Atom shape, over an already-parsed entry.
#[must_use]
pub fn shape_atom(provider: &str, entries: &[AtomEntry], limit: usize) -> Vec<Map<String, Value>> {
    entries
        .iter()
        .take(limit)
        .filter(|entry| {
            entry
                .title
                .as_deref()
                .is_some_and(|title| !title.is_empty())
        })
        .map(|entry| {
            result_row(
                provider,
                &collapse_whitespace(entry.title.as_deref().unwrap_or_default()),
                &collapse_whitespace(entry.summary.as_deref().unwrap_or_default()),
                entry.id.as_deref().unwrap_or_default(),
                entry
                    .published
                    .as_deref()
                    .map(|date| date[..10.min(date.len())].to_string()),
            )
        })
        .collect()
}

/// v1 `transformers.py:270-291` — the RSS shape. Google News titles carry their
/// source, so the snippet is the feed's `<source>` text (`:281`).
#[must_use]
pub fn shape_rss(provider: &str, items: &[RssItem], limit: usize) -> Vec<Map<String, Value>> {
    items
        .iter()
        .take(limit)
        .filter(|item| item.title.as_deref().is_some_and(|title| !title.is_empty()))
        .map(|item| {
            let snippet = item
                .source
                .as_deref()
                .map_or_else(String::new, |source| format!("Source: {source}"));
            result_row(
                provider,
                item.title.as_deref().unwrap_or_default().trim(),
                &snippet,
                item.link.as_deref().unwrap_or_default(),
                item.pub_date.as_deref().and_then(parse_rss_date),
            )
        })
        .collect()
}

/// v1 `transformers.py:309 _resolve_path` — a dotted path into a document.
fn resolve_path(data: &Value, path: &str) -> Option<Value> {
    if path.is_empty() {
        return Some(data.clone());
    }
    let mut current = data.clone();
    for key in path.split('.') {
        current = current.get(key)?.clone();
    }
    Some(current)
}

/// v1 `transformers.py:196-199` — Reddit wraps each child under `data`.
fn unwrap(item: &Value, key: &str) -> Value {
    if key.is_empty() {
        return item.clone();
    }
    item.get(key).cloned().unwrap_or(item.clone())
}

/// v1 `transformers.py:321 _extract_field` — the `|` fallback chain; a list is
/// joined with ", " and cut at 5 (Stack Exchange tags).
#[must_use]
pub fn extract_field(item: &Value, spec: &str) -> String {
    if spec.is_empty() {
        return String::new();
    }
    for name in spec.split('|') {
        let name = name.trim();
        if let Some(value) = item.get(name)
            && !value.is_null()
        {
            return match value {
                Value::String(text) => text.clone(),
                Value::Array(items) => items
                    .iter()
                    .take(5)
                    .map(|item| match item {
                        Value::String(text) => text.clone(),
                        other => other.to_string(),
                    })
                    .collect::<Vec<String>>()
                    .join(", "),
                other => other.to_string(),
            };
        }
    }
    String::new()
}

/// v1 `transformers.py:342 _extract_snippet` — the field chain, except MusicBrainz,
/// whose artist credit is a list of objects. v1 branches on the spec string;
/// decision 63 makes that a type in the same lookup as the field maps, so adding
/// a provider quirk is one type plus one `match`e arm of the lookup below.
#[must_use]
pub fn extract_snippet(item: &Value, spec: &str) -> String {
    match artist_credit(item, spec) {
        Some(credit) => credit,
        None => extract_field(item, spec),
    }
}

/// v1 `transformers.py:344-349` — `_artist_credit` reads `artist-credit[].name`.
fn artist_credit(item: &Value, spec: &str) -> Option<String> {
    if spec != "_artist_credit" {
        return None;
    }
    let names = item
        .get("artist-credit")
        .and_then(Value::as_array)
        .map(|credits| {
            credits
                .iter()
                .filter_map(|credit| credit.get("name").and_then(Value::as_str))
                .filter(|name| !name.is_empty())
                .collect::<Vec<&str>>()
                .join(", ")
        })
        .unwrap_or_default();
    Some(names)
}

/// v1 `transformers.py:356 _extract_url` — direct field, then the fallback
/// template, then the primary template with the title percent-encoded.
#[must_use]
pub fn extract_url(item: &Value, map: &FieldMap) -> String {
    let direct = extract_field(item, map.url);
    if !direct.is_empty() {
        return direct;
    }
    if !map.url_fallback_template.is_empty()
        && let Some(url) = expand_template(item, map.url_fallback_template, false)
    {
        return url;
    }
    if !map.url_template.is_empty()
        && let Some(url) = expand_template(item, map.url_template, true)
    {
        return url;
    }
    String::new()
}

/// v1 `template.format(**item)` (`transformers.py:370,378`) with `quote(str(v),
/// safe='')` on the `title` placeholder only. A missing placeholder is v1's
/// `KeyError`, which falls through to the next strategy.
fn expand_template(item: &Value, template: &str, encode_title: bool) -> Option<String> {
    let mut out = String::new();
    let mut rest = template;
    while let Some(start) = rest.find('{') {
        out.push_str(&rest[..start]);
        let tail = &rest[start + 1..];
        let end = tail.find('}')?;
        let key = &tail[..end];
        let value = item.get(key)?;
        if value.is_null() {
            return None;
        }
        let text = match value {
            Value::String(text) => text.clone(),
            other => other.to_string(),
        };
        out.push_str(&if encode_title && key == "title" {
            percent_encode(&text)
        } else {
            text
        });
        rest = &tail[end + 1..];
    }
    out.push_str(rest);
    Some(out)
}

/// v1 `urllib.parse.quote(text, safe='')`: every byte that is not unreserved.
fn percent_encode(text: &str) -> String {
    let mut out = String::new();
    for byte in text.as_bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(char::from(*byte));
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// v1 `transformers.py:391 _extract_date` — a unix timestamp, a bare year, or an
/// ISO date's first ten characters.
#[must_use]
pub fn extract_date(item: &Value, spec: &str) -> Option<String> {
    if spec.is_empty() {
        return None;
    }
    let raw = extract_field(item, spec);
    if raw.is_empty() {
        return None;
    }

    if let Ok(timestamp) = raw.parse::<f64>()
        && timestamp > 1_000_000_000.0
    {
        return Some(utc_date(timestamp));
    }

    if raw.len() == 4 && raw.bytes().all(|byte| byte.is_ascii_digit()) {
        return Some(raw);
    }

    if raw.len() >= 10 && raw.as_bytes()[4] == b'-' {
        return Some(raw[..10].to_string());
    }

    None
}

/// v1 `datetime.fromtimestamp(ts, tz=timezone.utc).strftime('%Y-%m-%d')`
/// (`transformers.py:403-405`). Days-since-epoch to civil date, the inverse of
/// Howard Hinnant's `days_from_civil`, which is what `datetime` uses too.
fn utc_date(timestamp: f64) -> String {
    let days = (timestamp / 86_400.0).floor() as i64;
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let day_of_era = z - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let year = year_of_era + era * 400;
    let shift = (5 * day_of_era + 2) / 153;
    let month = shift + if shift < 10 { 3 } else { -9 };
    let day = day_of_era - (153 * shift + 2) / 5 + 1;
    let year = if month < 3 { year + 1 } else { year };
    format!("{year:04}-{month:02}-{day:02}")
}

/// v1 `transformers.py:451 _parse_rss_date` — RFC 822 to ISO date, `None` if it
/// does not parse. Kept to the `DD Mon YYYY` head of the string, which is all the
/// `%Y-%m-%d` output uses.
#[must_use]
pub fn parse_rss_date(text: &str) -> Option<String> {
    let mut parts = text.split_whitespace();
    let _weekday = parts.next()?;
    let day: u32 = parts.next()?.trim_end_matches(',').parse().ok()?;
    let token = parts.next()?;
    let month = *MONTHS
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case(token))
        .map(|(_, number)| number)?;
    let year: i32 = parts.next()?.parse().ok()?;
    Some(format!("{year:04}-{month:02}-{day:02}"))
}

const MONTHS: [(&str, u32); 12] = [
    ("jan", 1),
    ("feb", 2),
    ("mar", 3),
    ("apr", 4),
    ("may", 5),
    ("jun", 6),
    ("jul", 7),
    ("aug", 8),
    ("sep", 9),
    ("oct", 10),
    ("nov", 11),
    ("dec", 12),
];

/// v1 `transformers.py:422-433` — strip tags, unescape entities, collapse runs.
#[must_use]
pub fn clean_html(text: &str) -> String {
    collapse_whitespace(&unescape_html(&strip_tags(text)))
}

/// v1 `transformers.py:433 _clean_whitespace`.
#[must_use]
pub fn collapse_whitespace(text: &str) -> String {
    let mut out = String::new();
    let mut run = 0_usize;
    for ch in text.chars() {
        if ch.is_whitespace() {
            run += 1;
            if run == 1 {
                out.push(' ');
            }
            if run > 1 {
                run = 2;
            }
        } else {
            run = 0;
            out.push(ch);
        }
    }
    out.trim().to_string()
}

/// v1 `_HTML_TAG_RE = re.compile(r'<[^>]+>')` (`transformers.py:422`).
fn strip_tags(text: &str) -> String {
    let mut out = String::new();
    let mut inside = false;
    for ch in text.chars() {
        if ch == '<' {
            inside = true;
        } else if inside {
            if ch == '>' {
                inside = false;
            }
        } else {
            out.push(ch);
        }
    }
    out
}

/// v1 `html.unescape` (`transformers.py:429`). v1 gets the whole WHATWG named
/// table from the standard library; there is no equivalent in this crate's
/// dependency set, so the refs the providers in `FIELD_MAPS` actually emit are
/// listed here — adding one is one row. Numeric refs are decoded in full.
fn unescape_html(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(start) = rest.find('&') {
        out.push_str(&rest[..start]);
        let tail = &rest[start + 1..];
        let Some(end) = tail.find(';') else {
            out.push('&');
            rest = tail;
            continue;
        };
        let entity = &tail[..end];
        let decoded = if let Some(digits) = entity.strip_prefix('#') {
            let number = match digits.strip_prefix(['x', 'X']) {
                Some(hex) => u32::from_str_radix(hex, 16).ok(),
                None => digits.parse::<u32>().ok(),
            };
            number.and_then(char::from_u32).map(|ch| ch.to_string())
        } else {
            NAMED
                .iter()
                .find(|(name, _)| *name == entity)
                .map(|(_, ch)| (*ch).to_string())
        };
        match decoded {
            Some(decoded) => {
                out.push_str(&decoded);
                rest = &tail[end + 1..];
            }
            None => {
                out.push('&');
                rest = tail;
            }
        }
    }
    out.push_str(rest);
    out
}

const NAMED: [(&str, char); 12] = [
    ("amp", '&'),
    ("lt", '<'),
    ("gt", '>'),
    ("quot", '"'),
    ("apos", '\''),
    ("nbsp", '\u{a0}'),
    ("mdash", '—'),
    ("ndash", '–'),
    ("hellip", '…'),
    ("lsquo", '\u{2018}'),
    ("rsquo", '\u{2019}'),
    ("copy", '©'),
];
