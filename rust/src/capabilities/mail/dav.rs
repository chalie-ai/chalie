//! The DAV wire: `PROPFIND`, `REPORT`, `GET`, `PUT`, `DELETE`, and the reading of a
//! `multistatus` answer, all over the [`HttpFetch`] seam.
//!
//! v1 writes none of this XML itself — it drives the `caldav` python library. So every
//! shape below is that library's own, read off its source, not off the RFC. The tree is the
//! one the shipped product runs: `~/.chalie/venv/lib/python3.11/site-packages/caldav/`,
//! python 3.11.14, **caldav 3.7.0**, icalendar 7.3.0, requests 2.34.2 (ledger row 99 — a
//! scratch venv is not evidence of shipped behaviour). An earlier revision of this header
//! pointed at a `backend/.venv` python 3.12 tree that no longer exists on disk, and four of
//! the ranges below were off by 50 to 96 lines because of it; re-resolved 11 Dec against the
//! installed copy. v1 only *floors* this dependency (`pyproject.toml`: `caldav>=1.3.0`), so
//! the installed version, not the floor, is the parity contract:
//!
//! * `PROPFIND` carries a `Depth` header and a `<d:propfind>` body built from the property
//!   list, and a `200` *or* a `207` with a body gets parsed (`davclient.py:649-685`).
//! * The principal comes from a `Depth: 0` `PROPFIND` of `{DAV:}current-user-principal`
//!   against the configured URL; a server that does not answer that property makes the
//!   configured URL the principal itself (`collection.py:483-489`).
//! * `{urn:ietf:params:xml:ns:caldav}calendar-home-set` is asked at `Depth: 0` off the
//!   principal, and a server without one makes the principal URL the calendar home — the
//!   library names GMX (Cosmo, which answers 400 to a Depth-1 PROPFIND of a non-collection)
//!   as the case that needs it: `collection.py:695-701` for the fallback, and
//!   `compatibility_hints.py:283` for the server that makes it hurt.
//! * The collection list is a `Depth: 1` `PROPFIND` of that home for the five props in
//!   `base_client.py:182-187`, sent by `get_calendars()` at `collection.py:263-265`.
//! * CardDAV asks for no address-book property at all. This build of the library has no
//!   `addressbook_home_set` — a grep over the whole package returns no hit — so v1's
//!   `_get_address_books` (`carddav_handler.py:299-318`) always comes back empty and
//!   `sync_contacts` falls back to the configured URL as one collection
//!   (`carddav_handler.py:82-92`). That dead end *is* the behaviour being ported; the fix,
//!   if there is one, belongs to a v1 bug report rather than to a silent rewrite here.
//! * A `PUT` of something *new* carries no precondition: v1's only `save()` call passes
//!   neither `no_overwrite` nor `no_create`, so `_save_plan` returns no wildcard and the
//!   write overwrites whatever the URL holds. An update over a fetched object is the other
//!   case, and it is guarded — see [`DavWire::put_if_unchanged`]. (An earlier note here
//!   claimed `If-Match` "never appears anywhere in the library". It does:
//!   `calendarobjectresource.py:1305-1325`. That was checked against `davclient.py` only.)
//!
//! What v1 got free from `requests` and this port has to ask the seam for is HTTP auth:
//! the wire writes its own `Authorization: Basic …` because `HttpRequest` carries headers
//! and no auth field. The library also re-negotiates to digest when a server refuses basic
//! (`davclient.py:78` `_should_negotiate_auth`); that negotiation is not ported — a row in
//! `rust/plan/gap-register.md`.

use std::sync::Arc;
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;

use super::xml::{Node, read_document};
use crate::capabilities::ports::{HttpFetch, HttpReply, HttpRequest, Method, TransportError};

/// The namespaces a DAV conversation lives in, plus the two vendor ones the library asks
/// props in.
pub const DAV_NS: &str = "DAV:";
pub const CALDAV_NS: &str = "urn:ietf:params:xml:ns:caldav";
pub const CARDDAV_NS: &str = "urn:ietf:params:xml:ns:carddav";
pub const APPLE_NS: &str = "http://apple.com/ns/ical/";
pub const CS_NS: &str = "http://calendarserver.org/ns/";

/// The prefixes request bodies are written with. A server matches on element *names*, so
/// the choice of prefix is free — but every prefix used has to be declared, and only the
/// ones used.
const NAMESPACES: [(&str, &str); 5] = [
    (DAV_NS, "d"),
    (CALDAV_NS, "c"),
    (CARDDAV_NS, "cr"),
    (APPLE_NS, "apple"),
    (CS_NS, "cs"),
];

/// Principal → `get_property(dav.CurrentUserPrincipal())`, caldav 3.7.0
/// `collection.py:484`. v1 only calls `principal()`; the library sends the probe.
pub const PRINCIPAL_PROPS: [&str; 1] = ["{DAV:}current-user-principal"];
/// caldav 3.7.0 `CALENDAR_HOME_SET_PROPS` (`base_client.py:181`) — a library constant,
/// not one v1 defines; v1 never names a prop list for this leg.
pub const CALENDAR_HOME_SET_PROPS: [&str; 1] = ["{urn:ietf:params:xml:ns:caldav}calendar-home-set"];
/// The home-collection `PROPFIND` at Depth 1, as `get_calendars()` sends it
/// (`collection.py:264`, `:271`), reached from v1 by `principal().calendars()`
/// (`collection.py:275-281`).
///
/// Three properties, though the library declares five. `CALENDAR_LIST_PROPS`
/// (`base_client.py:182-187`) lists `calendar-color` and `getctag` after these three; the
/// body builder maps every name through `_prop_name_to_element` (`base_client.py:36-67`),
/// which knows two tables of elements — DAV: and CALDAV: — and returns `None` for a name in
/// neither. Apple's colour and CalendarServer's ctag are in neither, so the builder drops
/// them and five declared names become three on the wire, confirmed against a live
/// transcript of v1's own handler on the shipped venv. Asking for five, as an earlier
/// revision of this constant did, sends a request v1 never makes.
pub const CALENDAR_LIST_PROPS: [&str; 3] = [
    "{DAV:}resourcetype",
    "{DAV:}displayname",
    "{urn:ietf:params:xml:ns:caldav}supported-calendar-component-set",
];
/// A collection's objects are listed by href and etag; their bodies come from a `GET`,
/// which is v1 `_extract_vcard_data` reaching for `.data` and then `load()`
/// (`carddav_handler.py:330-340`).
pub const OBJECT_PROPS: [&str; 1] = ["{DAV:}getetag"];
/// A `REPORT` asks for the data inline, so one round trip carries the ICS.
///
/// `schedule-tag` is not decoration, and dropping it is not a byte-level nicety: caldav
/// appends `{C}getetag` then `{C}schedule-tag` to every search REPORT of its own accord
/// (`collection.py:1767-1769`), and the tag it caches from that reply is what decides
/// **which** precondition header a later `save()` sends. Ask without it and an update
/// goes out unguarded where v1's went out guarded by `If-Schedule-Tag-Match`.
/// The order is the measured request transcript, not an alphabet.
pub const CALENDAR_QUERY_PROPS: [&str; 3] = [
    "{urn:ietf:params:xml:ns:caldav}calendar-data",
    "{DAV:}getetag",
    "{urn:ietf:params:xml:ns:caldav}schedule-tag",
];

/// The content type a DAV body has to be served as.
pub const XML_TYPE: &str = "application/xml; charset=utf-8";
/// caldav 3.7.0 `ICALH` (`base_client.py:33`) — the type an ICS `PUT` is served as.
pub const ICS_TYPE: &str = "text/calendar; charset=\"utf-8\"";
/// The type a vCard `PUT` is served as.
pub const VCARD_TYPE: &str = "text/vcard; charset=utf-8";

/// Why a DAV call came back with nothing usable.
#[derive(Clone, Debug)]
pub enum DavError {
    /// The request never got an answer.
    Transport(TransportError),
    /// A status outside the range the call accepts, with the URL it came from. v1's library
    /// raises its own error class here, carrying the server's body with it.
    Status { status: u16, url: String },
    /// A `200` or `207` whose body is not a readable `multistatus`.
    Malformed(String),
    /// A URL that cannot be joined with the href a server returned.
    BadUrl(String),
    /// A property in a namespace no request body can be written in.
    BadProp(String),
}

impl std::fmt::Display for DavError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DavError::Transport(why) => write!(f, "{why}"),
            DavError::Status { status, url } => write!(f, "HTTP {status} from {url}"),
            DavError::Malformed(why) => write!(f, "malformed DAV reply: {why}"),
            DavError::BadUrl(url) => write!(f, "unreadable URL: {url}"),
            DavError::BadProp(prop) => write!(f, "unknown property namespace: {prop}"),
        }
    }
}

impl std::error::Error for DavError {}

impl From<TransportError> for DavError {
    fn from(why: TransportError) -> Self {
        DavError::Transport(why)
    }
}

/// One property the server answered, keyed the way v1's library keys them: Clark notation,
/// `{namespace}name` — `base_client.py:59` strips exactly that form.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Prop {
    name: String,
    /// A leaf's value, as the server wrote it.
    text: Option<String>,
    /// The elements nested inside. `resourcetype` answers with `{DAV:}collection` and
    /// `{urn:…caldav}calendar`, and `current-user-principal` carries its href here rather
    /// than as text, so the nodes themselves have to be kept.
    children: Vec<Node>,
}

/// One `<response>` inside a `multistatus`: the object it describes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DavEntry {
    /// The href exactly as the server wrote it — still percent-encoded, because it is the
    /// URL the next request goes to.
    pub href: String,
    props: Vec<Prop>,
}

impl DavEntry {
    fn prop(&self, clark_name: &str) -> Option<&Prop> {
        self.props.iter().find(|prop| prop.name == clark_name)
    }

    /// The text of a leaf property, `None` when the server did not answer it.
    pub fn text(&self, clark_name: &str) -> Option<&str> {
        self.prop(clark_name).and_then(|prop| prop.text.as_deref())
    }

    /// The text of a property nested inside a property — the href under
    /// `current-user-principal`, the URL under `calendar-home-set`. Neither is a leaf, so
    /// `text` alone would never find them.
    pub fn nested_text(&self, clark_name: &str, child_name: &str) -> Option<&str> {
        self.prop(clark_name)
            .and_then(|prop| {
                prop.children
                    .iter()
                    .find(|child| clark_of(child) == child_name)
            })
            .and_then(|child| {
                if child.text.is_empty() {
                    None
                } else {
                    Some(child.text.as_str())
                }
            })
    }

    pub fn etag(&self) -> Option<&str> {
        self.text("{DAV:}getetag")
    }

    pub fn display_name(&self) -> Option<&str> {
        self.text("{DAV:}displayname")
    }

    /// The ICS or vCard body a server returned inline, whichever namespace it used.
    pub fn data(&self) -> Option<&str> {
        self.text("{urn:ietf:params:xml:ns:caldav}calendar-data")
            .or_else(|| self.text("{urn:ietf:params:xml:ns:carddav}address-data"))
    }

    /// Whether the resource reports this type — how v1 tells a calendar from a plain
    /// collection (`_extract_calendars_from_propfind_results`).
    pub fn is_type(&self, clark_name: &str) -> bool {
        self.prop("{DAV:}resourcetype").is_some_and(|prop| {
            prop.children
                .iter()
                .any(|child| clark_of(child) == clark_name)
        })
    }
}

/// An object fetched from its own URL: the body, plus the etag the server stamped it with,
/// which v1 keeps for the update and the delete.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RemoteObject {
    pub etag: Option<String>,
    pub text: String,
}

/// The DAV conversation. One wire per mail account: the transport, the one timeout every
/// DAV call uses, and the credentials to authorise with.
pub struct DavWire {
    http: Arc<dyn HttpFetch>,
    timeout: Duration,
    auth: Option<(String, String)>,
}

impl DavWire {
    pub fn new(http: Arc<dyn HttpFetch>, timeout: Duration) -> Self {
        Self {
            http,
            timeout,
            auth: None,
        }
    }

    /// v1 hands `DAVClient(url=…, username=…, password=…)` to its library
    /// (`carddav_handler.py:57-59`); the seam has no auth field, so the pair rides as a
    /// header written here.
    #[must_use]
    pub fn with_auth(mut self, username: &str, password: &str) -> Self {
        self.auth = Some((username.to_string(), password.to_string()));
        self
    }

    /// Ask a resource — or a collection to a depth — for a list of properties.
    pub fn propfind(
        &self,
        url: &str,
        depth: u8,
        props: &[&str],
    ) -> Result<Vec<DavEntry>, DavError> {
        let body = propfind_body(props)?;
        let request = HttpRequest::new(Method::Propfind, url.to_string(), self.timeout)
            .with_raw(XML_TYPE, body)
            .with_header("Depth", &depth.to_string());
        let reply = self.send(request)?;
        entries_for(&reply, url)
    }

    /// Ask a collection for the objects matching a filter — a time range, a UID.
    pub fn report(&self, url: &str, body: &str) -> Result<Vec<DavEntry>, DavError> {
        self.report_at(url, 1, body)
    }

    /// The same ask at an explicit depth, because the depth is part of the contract and
    /// is not always `1`: `caldav` 3.7.0 posts a `sync-collection` `REPORT` at
    /// `Depth: 0` (`collection.py:1816`, "depth is 1 for calendar-query; sync-collection
    /// needs 0") while every `calendar-query` it posts rides at `Depth: 1`. A CardDAV
    /// sync that sent the common depth would be refused by servers that check it.
    pub fn report_at(&self, url: &str, depth: u8, body: &str) -> Result<Vec<DavEntry>, DavError> {
        let request = HttpRequest::new(Method::Report, url.to_string(), self.timeout)
            .with_raw(XML_TYPE, body)
            .with_header("Depth", &depth.to_string());
        let reply = self.send(request)?;
        entries_for(&reply, url)
    }

    /// One object body plus its etag. v1 reaches this through `load()` when a listing came
    /// back without the object's data.
    pub fn get(&self, url: &str) -> Result<RemoteObject, DavError> {
        let reply = self.send(HttpRequest::new(Method::Get, url.to_string(), self.timeout))?;
        if reply.status != 200 {
            return Err(DavError::Status {
                status: reply.status,
                url: url.to_string(),
            });
        }
        Ok(RemoteObject {
            etag: header_or_none(&reply, "ETag"),
            text: reply.text.clone(),
        })
    }

    /// Write an object with no precondition at all — v1's `save_event()` case
    /// (`caldav_handler.py:365`), where nothing was ever fetched from that URL so the
    /// library had no cached tag to guard with. Kept apart from
    /// [`DavWire::put_if_unchanged`] on purpose: a reader must not "tidy" a guarded
    /// update into an unguarded create.
    pub fn put(
        &self,
        url: &str,
        content_type: &str,
        text: &str,
    ) -> Result<Option<String>, DavError> {
        self.put_if_unchanged(url, content_type, text, None, None)
    }

    /// Write an object, guarded by whatever the earlier reply handed back.
    ///
    /// The header choice belongs to caldav 3.7.0, not to taste. v1 calls
    /// `found_event.save()` with no arguments (`caldav_handler.py:458`), which means
    /// `precondition="auto"`, and under that setting a cached Schedule-Tag **wins over**
    /// a cached ETag (`calendarobjectresource.py:1317-1325`):
    ///
    /// * a Schedule-Tag goes out as `If-Schedule-Tag-Match`. This is the common case on
    ///   any server that answers one, and it is why [`CALENDAR_QUERY_PROPS`] asks for it;
    /// * otherwise a **strong** ETag goes out as `If-Match`. A `W/`-prefixed one never
    ///   does — `If-Match` compares strongly (RFC 9110 §13.1.1) so a weak tag could never
    ///   match. GMX hands out weak ETags on a PUT, and an update after one therefore
    ///   travels unguarded, deliberately, exactly as v1's does;
    /// * with neither cached, the write is unconditional.
    ///
    /// Empty strings count as absent, because that is Python truthiness at `:1322` and an
    /// empty `If-Match` is a header no server can satisfy.
    ///
    /// `If-None-Match` is never sent: the wildcard branch needs `no_overwrite` or
    /// `no_create`, and v1 passes neither (`_save_plan`, `:1298-1300`).
    pub fn put_if_unchanged(
        &self,
        url: &str,
        content_type: &str,
        text: &str,
        schedule_tag: Option<&str>,
        etag: Option<&str>,
    ) -> Result<Option<String>, DavError> {
        let schedule_tag = schedule_tag.filter(|value| !value.is_empty());
        let strong_etag = etag.filter(|value| !value.is_empty() && !value.starts_with("W/"));
        let mut request = HttpRequest::new(Method::Put, url.to_string(), self.timeout)
            .with_raw(content_type, text);
        if let Some(tag) = schedule_tag {
            request = request.with_header("If-Schedule-Tag-Match", tag);
        } else if let Some(tag) = strong_etag {
            request = request.with_header("If-Match", tag);
        }
        let reply = self.send(request)?;
        if !matches!(reply.status, 200..=299) {
            return Err(DavError::Status {
                status: reply.status,
                url: url.to_string(),
            });
        }
        Ok(header_or_none(&reply, "ETag"))
    }

    pub fn delete(&self, url: &str) -> Result<(), DavError> {
        let reply = self.send(HttpRequest::new(
            Method::Delete,
            url.to_string(),
            self.timeout,
        ))?;
        if !matches!(reply.status, 200..=299) {
            return Err(DavError::Status {
                status: reply.status,
                url: url.to_string(),
            });
        }
        Ok(())
    }

    /// The principal URL, or the configured URL when the server reports no
    /// current-user-principal — the fallback the library takes and logs
    /// (`collection.py:339-344`).
    pub fn principal_url(&self, base: &str) -> Result<String, DavError> {
        let entries = self.propfind(base, 0, &PRINCIPAL_PROPS)?;
        let href = entries
            .iter()
            .find_map(|entry| entry.nested_text("{DAV:}current-user-principal", "{DAV:}href"));
        match href {
            Some(href) => join_url(base, href),
            None => Ok(base.to_string()),
        }
    }

    /// The calendar home, or the principal itself when the server has no home-set
    /// (`davclient.py:487-491`).
    pub fn calendar_home(&self, principal: &str) -> Result<String, DavError> {
        let entries = self.propfind(principal, 0, &CALENDAR_HOME_SET_PROPS)?;
        let href = entries.iter().find_map(|entry| {
            entry.nested_text(
                "{urn:ietf:params:xml:ns:caldav}calendar-home-set",
                "{DAV:}href",
            )
        });
        match href {
            Some(href) => join_url(principal, href),
            None => Ok(principal.to_string()),
        }
    }

    /// The collections under a home — calendars, or the address books v1 never manages to
    /// ask for and therefore always falls back past.
    pub fn collections(&self, home: &str) -> Result<Vec<DavEntry>, DavError> {
        self.propfind(home, 1, &CALENDAR_LIST_PROPS)
    }

    /// The objects of one collection, listed by href and etag.
    pub fn objects(&self, collection: &str) -> Result<Vec<DavEntry>, DavError> {
        self.propfind(collection, 1, &OBJECT_PROPS)
    }

    /// One request: credentials spliced in, a transport failure turned into the wire's own
    /// error.
    fn send(&self, request: HttpRequest) -> Result<HttpReply, DavError> {
        let request = match &self.auth {
            Some((user, pass)) => request.with_header(
                "Authorization",
                &format!("Basic {}", STANDARD.encode(format!("{user}:{pass}"))),
            ),
            None => request,
        };
        self.http.send(&request).map_err(DavError::Transport)
    }
}

/// The library parses a `200` exactly as readily as a `207` (`davclient.py:682`), so
/// anything else is a status error.
fn entries_for(reply: &HttpReply, url: &str) -> Result<Vec<DavEntry>, DavError> {
    if matches!(reply.status, 200 | 207) {
        if reply.text.trim().is_empty() {
            return Ok(Vec::new());
        }
        return read_multistatus(&reply.text);
    }
    Err(DavError::Status {
        status: reply.status,
        url: url.to_string(),
    })
}

/// Read the `multistatus` a `PROPFIND` or `REPORT` answers with. A property carried by a
/// `propstat` that was not granted is dropped rather than kept as empty: the library keys
/// only the `200` ones, which is why a missing `displayname` reads as absent in v1 and not
/// as `""`.
pub fn read_multistatus(text: &str) -> Result<Vec<DavEntry>, DavError> {
    let root = read_document(text).map_err(|why| DavError::Malformed(why.to_string()))?;
    if !root.matches("multistatus", Some(DAV_NS)) {
        return Err(DavError::Malformed(format!(
            "expected a multistatus, got <{}>",
            root.name
        )));
    }
    let mut out = Vec::new();
    for response in root.children("response", Some(DAV_NS)) {
        let href = response
            .text_of("href", Some(DAV_NS))
            .unwrap_or_default()
            .to_string();
        let mut props = Vec::new();
        read_props(&mut props, response.child("prop", Some(DAV_NS)));
        for stat in response.children("propstat", Some(DAV_NS)) {
            if granted(stat) {
                read_props(&mut props, stat.child("prop", Some(DAV_NS)));
            }
        }
        out.push(DavEntry { href, props });
    }
    Ok(out)
}

fn read_props(into: &mut Vec<Prop>, prop: Option<&Node>) {
    let Some(prop) = prop else { return };
    for node in &prop.children {
        into.push(Prop {
            name: clark_of(node),
            text: if node.children.is_empty() {
                Some(node.text.clone())
            } else {
                None
            },
            children: node.children.clone(),
        });
    }
}

/// `<d:status>HTTP/1.1 200 OK</d:status>` — the middle token is the one that decides.
fn granted(stat: &Node) -> bool {
    stat.child("status", Some(DAV_NS))
        .and_then(|status| status.text.split_whitespace().nth(1))
        .is_some_and(|code| code == "200")
}

/// A node's Clark name, the way v1's library keys properties.
fn clark_of(node: &Node) -> String {
    match &node.namespace {
        // `{namespace}name` — the brace closes before the local name, exactly the form
        // `base_client.py:59` splits.
        Some(uri) => format!("{{{uri}}}{name}", name = node.name),
        None => node.name.clone(),
    }
}

/// One Clark-notated property name, as the prefixed element a request body carries.
fn prefixed(name: &str) -> Result<String, DavError> {
    let (uri, local) = match (name.strip_prefix('{'), name.find('}')) {
        (Some(rest), Some(close)) => (Some(&rest[..close - 1]), &name[close + 1..]),
        _ => (None, name),
    };
    let uri = uri.unwrap_or(DAV_NS);
    let prefix = NAMESPACES
        .iter()
        .find(|(known, _)| *known == uri)
        .ok_or_else(|| DavError::BadProp(name.to_string()))?
        .1;
    Ok(format!("{prefix}:{local}"))
}

/// One property name per prefixed element.
fn elements_for(props: &[&str]) -> Result<Vec<String>, DavError> {
    props
        .iter()
        .map(|name| Ok(format!("<{}/>", prefixed(name)?)))
        .collect()
}

/// The declarations the prefixes in these elements need. `d:` always leads, because every
/// body opens with it, so it is never repeated below.
fn declarations(elements: &[String]) -> Vec<(String, String)> {
    let mut declared: Vec<(String, String)> = vec![(DAV_NS.to_string(), "d".to_string())];
    for element in elements {
        let prefix = element
            .trim_start_matches('<')
            .split(':')
            .next()
            .unwrap_or_default();
        if declared.iter().any(|(_, held)| held == prefix) {
            continue;
        }
        if let Some((uri, _)) = NAMESPACES.iter().find(|(_, held)| *held == prefix) {
            declared.push(((*uri).to_string(), prefix.to_string()));
        }
    }
    declared
}

fn open_with(tag: &str, declared: &[(String, String)]) -> String {
    let decls: String = declared
        .iter()
        .map(|(uri, prefix)| format!(" xmlns:{prefix}=\"{uri}\""))
        .collect();
    format!("{tag}{decls}>")
}

/// The `<d:propfind>` body, declaring only the namespaces its properties use.
pub fn propfind_body(props: &[&str]) -> Result<String, DavError> {
    let elements = elements_for(props)?;
    let root = open_with("<d:propfind", &declarations(&elements));
    Ok(format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n{root}<d:prop>{}</d:prop></d:propfind>",
        elements.concat()
    ))
}

/// The `<c:calendar-query>` body for a time range, a UID, or both — the shape v1's
/// `calendar.search(start=…, end=…)` and `search(uid=…)` reach for
/// (`caldav_handler.py:388`, `:477`, `:632`).
pub fn calendar_query(
    range: Option<(&str, &str)>,
    uid: Option<&str>,
    props: &[&str],
) -> Result<String, DavError> {
    let elements = elements_for(props)?;
    let mut declared = declarations(&elements);
    if !declared.iter().any(|(uri, _)| uri == CALDAV_NS) {
        declared.push((CALDAV_NS.to_string(), "c".to_string()));
    }
    let root = open_with("<c:calendar-query", &declared);

    let mut filter = String::new();
    if let Some((start, end)) = range {
        filter.push_str(&format!("<c:time-range start=\"{start}\" end=\"{end}\"/>"));
    }
    if let Some(uid) = uid {
        // `i;octet`, not `i;unicode-casemap`: caldav's `_collation_str` falls through to
        // `i;octet` for a UID filter because a UID match is case-sensitive
        // (`search.py:52-60`, `:145-150`), and a live 3.7.0 transcript confirms it. The
        // lenient collation would match a UID v1's server refused to match, so it is a
        // behaviour difference dressed up as an attribute value.
        filter.push_str(&format!(
            "<c:prop-filter name=\"UID\"><c:text-match collation=\"i;octet\" test=\"{t}\">{t}</c:text-match></c:prop-filter>",
            t = escape(uid)
        ));
    }
    Ok(format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n{root}<d:prop>{}</d:prop><c:filter><c:comp-filter name=\"VCALENDAR\"><c:comp-filter name=\"VEVENT\">{filter}</c:comp-filter></c:comp-filter></c:filter></c:calendar-query>",
        elements.concat()
    ))
}

/// Join an href a server returned with the URL the request went to: an absolute href is
/// already the answer, anything else is rooted at the server — what `_make_absolute_url`
/// (`base_client.py:118-128`) does with a `urljoin`.
pub fn join_url(base: &str, href: &str) -> Result<String, DavError> {
    let href = href.trim();
    if href.is_empty() {
        return Ok(base.to_string());
    }
    if href.starts_with("http://") || href.starts_with("https://") {
        return Ok(href.to_string());
    }
    let (scheme, rest) = if let Some(rest) = base.strip_prefix("https://") {
        ("https://", rest)
    } else if let Some(rest) = base.strip_prefix("http://") {
        ("http://", rest)
    } else {
        return Err(DavError::BadUrl(base.to_string()));
    };
    let authority_end = rest.find('/').unwrap_or(rest.len());
    let path = if href.starts_with('/') {
        href.to_string()
    } else {
        format!("/{href}")
    };
    Ok(format!("{scheme}{}{path}", &rest[..authority_end]))
}

fn header_or_none(reply: &HttpReply, name: &str) -> Option<String> {
    let value = reply.header(name);
    if value.is_empty() { None } else { Some(value) }
}

/// The five characters that would otherwise change what an element means.
fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::sync::Mutex;

    use serde_json::Value;

    use super::*;
    use crate::capabilities::ports::{TransportError, TransportKind};

    /// The fake transport: a queue of replies in the order they are asked for, and every
    /// request that came through.
    struct Queue {
        replies: Mutex<Vec<HttpReply>>,
        calls: Mutex<Vec<HttpRequest>>,
    }

    impl Queue {
        fn new(replies: Vec<HttpReply>) -> Arc<Self> {
            Arc::new(Self {
                replies: Mutex::new(replies),
                calls: Mutex::new(Vec::new()),
            })
        }

        fn calls(&self) -> Vec<HttpRequest> {
            self.calls.lock().unwrap().clone()
        }
    }

    impl HttpFetch for Queue {
        fn send(&self, request: &HttpRequest) -> Result<HttpReply, TransportError> {
            self.calls.lock().unwrap().push(request.clone());
            let mut replies = self.replies.lock().unwrap();
            if replies.is_empty() {
                return Err(TransportError::new(
                    TransportKind::Unreachable,
                    "nothing queued",
                ));
            }
            Ok(replies.remove(0))
        }
    }

    fn body_reply(status: u16, text: &str) -> HttpReply {
        let mut reply = HttpReply::ok_json(status, Value::Null);
        reply.text = text.to_string();
        reply
    }

    fn header_reply(status: u16, text: &str, headers: &[(&str, &str)]) -> HttpReply {
        let mut reply = body_reply(status, text);
        reply.headers = headers
            .iter()
            .map(|(name, value)| ((*name).to_string(), (*value).to_string()))
            .collect::<HashMap<_, _>>();
        reply
    }

    fn header<'a>(request: &'a HttpRequest, name: &str) -> Option<&'a str> {
        request.headers.get(name).and_then(Value::as_str)
    }

    const MULTISTATUS: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<D:multistatus xmlns:D="DAV:" xmlns:C="urn:ietf:params:xml:ns:caldav">
  <D:response>
    <D:href>/cal/home/work/1.ics</D:href>
    <D:propstat>
      <D:prop><D:getetag>"abc"</D:getetag><C:calendar-data>BEGIN:VEVENT&#13;END:VEVENT</C:calendar-data></D:prop>
      <D:status>HTTP/1.1 200 OK</D:status>
    </D:propstat>
    <D:propstat>
      <D:prop><D:displayname/></D:prop>
      <D:status>HTTP/1.1 404 Not Found</D:status>
    </D:propstat>
  </D:response>
</D:multistatus>"#;

    #[test]
    fn a_propfind_body_asks_for_its_props_and_declares_only_used_namespaces() {
        let body = propfind_body(&CALENDAR_LIST_PROPS).expect("built");
        // v1's library serialises with lxml, which writes its own prolog
        // (`base_client.py:273`, `xml_declaration=True`); this writes double quotes where
        // lxml writes single, which no parser on either side can tell apart.
        assert!(body.starts_with("<?xml version=\"1.0\" encoding=\"utf-8\"?>\n"));
        assert!(body.contains("<d:propfind xmlns:d=\"DAV:\" "));
        assert!(body.contains("<d:resourcetype/>"));
        assert!(body.contains("<c:supported-calendar-component-set/>"));
        // Both of these are declared in the library's list and dropped when it builds the
        // body (`base_client.py:36-67`), so v1 never asks for either. Sending them anyway
        // is a request the shipped product does not make.
        assert!(
            !body.contains("calendar-color"),
            "no apple colour on the wire"
        );
        assert!(
            !body.contains("getctag"),
            "no calendarserver ctag on the wire"
        );
        assert!(!body.contains("xmlns:cr"), "carddav is not asked for here");
        assert_eq!(
            body.matches("xmlns:d=").count(),
            1,
            "the root declares d: once and that is enough"
        );
    }

    #[test]
    fn a_prop_in_an_unknown_namespace_is_refused_rather_than_invented() {
        assert!(matches!(
            propfind_body(&["{urn:example}thing"]),
            Err(DavError::BadProp(_))
        ));
    }

    #[test]
    fn zz_probe_body() {
        eprintln!(
            "PROBE {}",
            propfind_body(&CALENDAR_LIST_PROPS).expect("built")
        );
    }

    #[test]
    fn a_propfind_carries_a_depth_and_parses_the_multistatus_back() {
        let queue = Queue::new(vec![body_reply(207, MULTISTATUS)]);
        let wire = DavWire::new(queue.clone(), Duration::from_secs(10));
        let entries = wire
            .propfind("https://cal.example/home/", 1, &OBJECT_PROPS)
            .expect("entries");
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].href, "/cal/home/work/1.ics");
        assert_eq!(entries[0].etag(), Some("\"abc\""));
        assert_eq!(entries[0].data(), Some("BEGIN:VEVENT\rEND:VEVENT"));

        let calls = queue.calls();
        let call = &calls[0];
        assert_eq!(call.method, Method::Propfind);
        assert_eq!(call.url, "https://cal.example/home/");
        assert_eq!(header(call, "Depth"), Some("1"));
        assert_eq!(
            call.raw.as_ref().map(|raw| raw.content_type.as_str()),
            Some(XML_TYPE)
        );
    }

    #[test]
    fn a_denied_propstat_is_dropped_not_stored_as_empty() {
        let entries = read_multistatus(MULTISTATUS).expect("read");
        assert_eq!(entries[0].display_name(), None);
    }

    #[test]
    fn a_two_hundred_is_parsed_as_readily_as_a_two_hundred_seven() {
        let queue = Queue::new(vec![body_reply(200, MULTISTATUS)]);
        let wire = DavWire::new(queue, Duration::from_secs(10));
        assert_eq!(
            wire.propfind("https://cal.example/home/", 1, &OBJECT_PROPS)
                .expect("parsed")
                .len(),
            1
        );
    }

    #[test]
    fn any_other_status_comes_back_as_itself() {
        let queue = Queue::new(vec![body_reply(401, "")]);
        let wire = DavWire::new(queue, Duration::from_secs(10));
        assert!(matches!(
            wire.propfind("https://cal.example/home/", 0, &PRINCIPAL_PROPS),
            Err(DavError::Status { status: 401, .. })
        ));
    }

    #[test]
    fn a_body_that_is_not_a_multistatus_is_malformed() {
        assert!(matches!(
            read_multistatus("<D:error xmlns:D=\"DAV:\"/>"),
            Err(DavError::Malformed(_))
        ));
    }

    #[test]
    fn a_server_with_no_principal_gives_its_own_url_back() {
        let queue = Queue::new(vec![body_reply(
            207,
            r#"<D:multistatus xmlns:D="DAV:"><D:response><D:href>/.webdav/</D:href></D:response></D:multistatus>"#,
        )]);
        let wire = DavWire::new(queue, Duration::from_secs(10));
        assert_eq!(
            wire.principal_url("https://cal.example/.webdav/")
                .expect("principal"),
            "https://cal.example/.webdav/"
        );
    }

    #[test]
    fn a_principal_href_is_joined_onto_the_server() {
        let queue = Queue::new(vec![body_reply(
            207,
            r#"<D:multistatus xmlns:D="DAV:"><D:response><D:href>/.webdav/</D:href><D:prop><D:current-user-principal><D:href>/principals/me/</D:href></D:current-user-principal></D:prop></D:response></D:multistatus>"#,
        )]);
        let wire = DavWire::new(queue, Duration::from_secs(10));
        assert_eq!(
            wire.principal_url("https://cal.example/.webdav/")
                .expect("principal"),
            "https://cal.example/principals/me/"
        );
    }

    #[test]
    fn a_calendar_home_falls_back_to_the_principal() {
        let queue = Queue::new(vec![body_reply(
            207,
            r#"<D:multistatus xmlns:D="DAV:"><D:response><D:href>/principals/me/</D:href></D:response></D:multistatus>"#,
        )]);
        let wire = DavWire::new(queue, Duration::from_secs(10));
        assert_eq!(
            wire.calendar_home("https://cal.example/principals/me/")
                .expect("home"),
            "https://cal.example/principals/me/"
        );
    }

    #[test]
    fn a_calendar_home_href_is_read_out_of_the_property_that_carries_it() {
        let queue = Queue::new(vec![body_reply(
            207,
            r#"<D:multistatus xmlns:D="DAV:" xmlns:C="urn:ietf:params:xml:ns:caldav"><D:response><D:href>/principals/me/</D:href><D:prop><C:calendar-home-set><D:href>/calendars/me/</D:href></C:calendar-home-set></D:prop></D:response></D:multistatus>"#,
        )]);
        let wire = DavWire::new(queue, Duration::from_secs(10));
        assert_eq!(
            wire.calendar_home("https://cal.example/principals/me/")
                .expect("home"),
            "https://cal.example/calendars/me/"
        );
    }

    #[test]
    fn a_report_carries_the_time_range_and_asks_for_the_data_inline() {
        let body = calendar_query(
            Some(("20261201T000000Z", "20261231T235959Z")),
            None,
            &CALENDAR_QUERY_PROPS,
        )
        .expect("built");
        assert!(body.contains(
            "<c:calendar-query xmlns:d=\"DAV:\" xmlns:c=\"urn:ietf:params:xml:ns:caldav\">"
        ));
        assert!(
            body.contains("<c:time-range start=\"20261201T000000Z\" end=\"20261231T235959Z\"/>")
        );
        assert!(body.contains("<c:calendar-data/>"));
        assert!(body.ends_with("</c:calendar-query>"));
    }

    #[test]
    fn a_uid_filter_escapes_whatever_the_uid_holds() {
        let body = calendar_query(None, Some("a<b&c"), &CALENDAR_QUERY_PROPS).expect("built");
        assert!(body.contains("test=\"a&lt;b&amp;c\""));
        assert!(body.contains(">a&lt;b&amp;c</c:text-match>"));
    }

    #[test]
    fn a_report_is_a_report_at_depth_one() {
        let queue = Queue::new(vec![body_reply(207, MULTISTATUS)]);
        let wire = DavWire::new(queue.clone(), Duration::from_secs(10));
        wire.report("https://cal.example/cal/", "<c:calendar-query/>")
            .expect("entries");
        let calls = queue.calls();
        assert_eq!(calls[0].method, Method::Report);
        assert_eq!(header(&calls[0], "Depth"), Some("1"));
    }

    #[test]
    fn a_get_returns_the_body_and_the_etag_together() {
        let queue = Queue::new(vec![header_reply(
            200,
            "BEGIN:VCARD\r\nEND:VCARD",
            &[("Etag", "\"v1\"")],
        )]);
        let wire = DavWire::new(queue, Duration::from_secs(10));
        let object = wire.get("https://cal.example/cards/a.vcf").expect("got");
        assert_eq!(object.etag.as_deref(), Some("\"v1\""));
        assert_eq!(object.text, "BEGIN:VCARD\r\nEND:VCARD");
    }

    #[test]
    fn a_put_writes_as_the_type_asked_and_asks_for_nothing_first() {
        let queue = Queue::new(vec![header_reply(204, "", &[("Etag", "\"v2\"")])]);
        let wire = DavWire::new(queue.clone(), Duration::from_secs(10));
        let etag = wire
            .put("https://cal.example/cal/1.ics", ICS_TYPE, "BEGIN:VCALENDAR")
            .expect("written");
        assert_eq!(etag.as_deref(), Some("\"v2\""));
        let calls = queue.calls();
        let call = &calls[0];
        assert_eq!(call.method, Method::Put);
        assert_eq!(
            call.raw.as_ref().map(|raw| raw.content_type.as_str()),
            Some(ICS_TYPE)
        );
        assert_eq!(
            call.raw.as_ref().map(|raw| raw.text.as_str()),
            Some("BEGIN:VCALENDAR")
        );
        assert!(
            call.headers.get("If-Match").is_none() && call.headers.get("If-None-Match").is_none(),
            "v1's library sends no conditional header, so neither does this"
        );
    }

    #[test]
    fn a_cached_schedule_tag_guards_the_write_and_beats_the_etag() {
        let queue = Queue::new(vec![header_reply(204, "", &[])]);
        let wire = DavWire::new(queue.clone(), Duration::from_secs(10));
        wire.put_if_unchanged(
            "https://cal.example/cal/1.ics",
            ICS_TYPE,
            "BEGIN:VCALENDAR",
            Some("st-9"),
            Some("\"v1\""),
        )
        .expect("written");
        let call = &queue.calls()[0];
        // save()'s default is precondition="auto", under which the tag wins (:1322).
        assert_eq!(
            call.headers
                .get("If-Schedule-Tag-Match")
                .and_then(Value::as_str),
            Some("st-9")
        );
        assert!(
            call.headers.get("If-Match").is_none(),
            "two preconditions cannot travel on one PUT, so the tag that loses is dropped"
        );
    }

    #[test]
    fn a_weak_etag_is_never_sent_as_if_match() {
        let queue = Queue::new(vec![header_reply(204, "", &[])]);
        let wire = DavWire::new(queue.clone(), Duration::from_secs(10));
        wire.put_if_unchanged(
            "https://cal.example/cal/1.ics",
            ICS_TYPE,
            "BEGIN:VCALENDAR",
            None,
            Some("W/\"v1\""),
        )
        .expect("written");
        let call = &queue.calls()[0];
        assert!(
            call.headers.get("If-Match").is_none(),
            "If-Match compares strongly, so a weak tag could never match and v1 omits it"
        );
    }

    #[test]
    fn a_strong_etag_guards_the_write_when_no_tag_was_cached() {
        let queue = Queue::new(vec![header_reply(204, "", &[])]);
        let wire = DavWire::new(queue.clone(), Duration::from_secs(10));
        wire.put_if_unchanged(
            "https://cal.example/cal/1.ics",
            ICS_TYPE,
            "BEGIN:VCALENDAR",
            Some(""),
            Some("\"v1\""),
        )
        .expect("written");
        let call = &queue.calls()[0];
        assert_eq!(
            call.headers.get("If-Match").and_then(Value::as_str),
            Some("\"v1\"")
        );
        assert!(call.headers.get("If-Schedule-Tag-Match").is_none());
    }

    #[test]
    fn a_report_asks_for_the_tag_that_decides_the_update_precondition() {
        let body = calendar_query(None, Some("uid-1"), &CALENDAR_QUERY_PROPS).expect("built");
        assert!(body.contains("<c:calendar-data/>"), "{body}");
        assert!(body.contains("<d:getetag/>"), "{body}");
        assert!(body.contains("<c:schedule-tag/>"), "{body}");
        assert!(
            body.find("<c:calendar-data/>") < body.find("<d:getetag/>")
                && body.find("<d:getetag/>") < body.find("<c:schedule-tag/>"),
            "the props travel in the order the library appends them, not sorted"
        );
        assert!(
            body.contains("collation=\"i;octet\""),
            "a UID match is case-sensitive in caldav, so octet is what goes on the wire"
        );
    }

    #[test]
    fn a_failed_delete_names_the_url_it_failed_on() {
        let queue = Queue::new(vec![body_reply(404, "")]);
        let wire = DavWire::new(queue, Duration::from_secs(10));
        match wire.delete("https://cal.example/cal/gone.ics") {
            Err(DavError::Status { status, url }) => {
                assert_eq!(status, 404);
                assert_eq!(url, "https://cal.example/cal/gone.ics");
            }
            other => panic!("expected a 404, got {other:?}"),
        }
    }

    #[test]
    fn credentials_ride_as_a_basic_header_on_every_call() {
        let queue = Queue::new(vec![body_reply(207, MULTISTATUS)]);
        let wire = DavWire::new(queue.clone(), Duration::from_secs(10)).with_auth("me", "p@ss");
        wire.propfind("https://cal.example/home/", 1, &OBJECT_PROPS)
            .expect("entries");
        let calls = queue.calls();
        // `me:p@ss` in base64, written out rather than recomputed.
        assert_eq!(
            header(&calls[0], "Authorization"),
            Some("Basic bWU6cEBzcw==")
        );
    }

    #[test]
    fn hrefs_join_onto_the_server_and_absolute_ones_pass_through() {
        assert_eq!(
            join_url("https://cal.example/caldav/me/", "/cal/me/1.ics").expect("joined"),
            "https://cal.example/cal/me/1.ics"
        );
        assert_eq!(
            join_url("https://cal.example/caldav/me/", "sub/1.ics").expect("joined"),
            "https://cal.example/sub/1.ics"
        );
        assert_eq!(
            join_url("https://cal.example/", "https://other.example/a.ics").expect("joined"),
            "https://other.example/a.ics"
        );
        assert!(matches!(
            join_url("cal.example/", "/a.ics"),
            Err(DavError::BadUrl(_))
        ));
    }

    #[test]
    fn a_collection_is_told_by_what_it_reports_itself_to_be() {
        let entries = read_multistatus(
            r#"<D:multistatus xmlns:D="DAV:" xmlns:C="urn:ietf:params:xml:ns:caldav"><D:response><D:href>/cal/me/work/</D:href><D:prop><D:resourcetype><D:collection/><C:calendar/></D:resourcetype><D:displayname>Work</D:displayname></D:prop></D:response></D:multistatus>"#,
        )
        .expect("read");
        assert!(entries[0].is_type("{urn:ietf:params:xml:ns:caldav}calendar"));
        assert!(!entries[0].is_type("{urn:ietf:params:xml:ns:carddav}addressbook"));
        assert_eq!(entries[0].display_name(), Some("Work"));
    }
}
