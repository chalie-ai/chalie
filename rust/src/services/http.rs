//! The outbound HTTP seam, driven by the framework's client.
//!
//! [`crate::capabilities::ports::HttpFetch`] is the one handover every capability uses for its
//! wire calls, and until now it had no production implementor: the six `impl HttpFetch` in this
//! crate are scripted fakes inside `#[cfg(test)]`, which is why the whole capability layer
//! compiles and tests green without being able to open a socket. v1 needs no seam here at all --
//! it calls `requests.Session.get/post/propfind` directly -- so this file is the port of *that*:
//! one `HttpFetch` per process, whose behaviour matches what a `requests` session does with the
//! same fields, not what a REST client would prefer.
//!
//! Rule 22 says framework first, so the transport is `laravel::http::client`, which is reqwest
//! over the app's registered `Client` (`laravel-rust-0.2.0/src/foundation/providers.rs:25`) with
//! redirects on and a 10s connect budget. Three of its properties are what make it usable for
//! DAV at all: `request()` takes an `http::Method`, so `PROPFIND` and `REPORT` are expressible;
//! `configure_transport` reaches the builder, so `verify_ssl: false` is honoured the way UniFi's
//! self-signed consoles need; and the response hands back headers and text without demanding a
//! content type, which an XML `multistatus` body requires.
//!
//! The call is made through [`super::bridge`], because this trait is synchronous and the client
//! is not. Nothing in this file names `tokio` -- that is the bridge's one job.

use std::collections::HashMap;
use std::time::Duration;

use laravel::http::client::{self, Error};

// `ConnectionError`'s chain is read through the trait method, which the struct's own inherent
// `source` field shadows by name -- without this alias the call resolves to the private field.
use serde_json::Value;
use std::error::Error as _;

use crate::capabilities::{
    HttpFetch, HttpReply, HttpRequest, Method, TransportError, TransportKind,
};

/// The seam's verb, as the wire spells its verb, as the wire spells it.
///
/// `PROPFIND` and `REPORT` are why this is not a match on a REST client's own enum: they are
/// tokens, and `http::Method::from_bytes` accepts any of them. The two that look like they could be
/// served by an existing verb deliberately are not -- a `PROPFIND` sent as `POST` gets a `405` from a
/// calendar server, and the failure reads as a broken account rather than as a wrong verb.
///
/// An `Option`, and the caller refuses rather than substituting: a method name that will not parse is
/// a bug in this file, and downgrading it to `GET` would turn a loud bug into a request that quietly
/// asks a server for the wrong thing.
fn wire(method: Method) -> Option<client::reqwest::Method> {
    let text: &'static [u8] = match method {
        Method::Get => b"GET",
        Method::Post => b"POST",
        Method::Patch => b"PATCH",
        Method::Put => b"PUT",
        Method::Delete => b"DELETE",
        Method::Propfind => b"PROPFIND",
        Method::Report => b"REPORT",
    };

    client::reqwest::Method::from_bytes(text).ok()
}

/// v1 merges `cookies=` into the `Cookie` header of the request it sends
/// (`requests/sessions.py`, `prepare_cookies`), so the map is rendered here rather than handed to
/// a jar. Sorted, because a `HashMap` iteration order would make two identical requests differ on
/// the wire and make a cache or a test flaky.
fn cookie_header(cookies: &HashMap<String, String>) -> Option<String> {
    if cookies.is_empty() {
        return None;
    }

    let mut names: Vec<&String> = cookies.keys().collect();
    names.sort();

    Some(
        names
            .iter()
            .map(|name| format!("{name}={}", cookies[*name]))
            .collect::<Vec<_>>()
            .join("; "),
    )
}

/// The name and value of one `Set-Cookie` line, dropping its attributes.
///
/// v1's `resp.cookies` is a jar that keys on the name only, so `expires` and `path` never reach a
/// caller. The same is true here, which is why a `Max-Age` value cannot be mistaken for the
/// cookie's own value: the first `=` wins and the rest is discarded.
fn set_cookie_name_value(line: &str) -> Option<(String, String)> {
    let pair = line.split(';').next()?.split_once('=')?;
    let name = pair.0.trim();
    if name.is_empty() {
        return None;
    }

    Some((name.to_owned(), pair.1.trim().to_owned()))
}

/// Repeated headers, joined the way `requests` joins them.
///
/// `resp.headers` in v1 is a `CaseInsensitiveDict`, and a server that sends `Set-Cookie` twice
/// reads back as one comma-joined string. A `HashMap` cannot hold both, so the join happens
/// before the map is built -- otherwise a login that issues two cookies would lose one, and the
/// symptom is a session that silently never forms.
fn join(values: Vec<String>) -> String {
    values.join(", ")
}

/// v1 `resp.json()` inside `try: … except ValueError:` -- a body that is not JSON is not an
/// error, it is a body. `HttpReply::payload` already performs the reading half of that
/// (`ports.rs`), which is why a null here means "not JSON" rather than "empty".
fn body_value(text: &str) -> Value {
    serde_json::from_str(text).unwrap_or(Value::Null)
}

/// Why a request got no response, in the seam's words.
///
/// Split out from [`classify`] so the interesting half -- reading a chain rather than a
/// string -- is testable without a live socket. The timeout is passed in because the client
/// reports it as a flag on the error rather than as a variant, and `is_timeout()` is the only
/// public accessor it has: the client's own `kind` field is `pub(super)` and unreachable from
/// here, so the chain is what is available to discriminate on.
fn kind_of(
    timeout: bool,
    root: Option<&(dyn std::error::Error + 'static)>,
) -> (TransportKind, bool) {
    if timeout {
        return (TransportKind::Timeout, false);
    }

    let mut cursor = root;
    while let Some(error) = cursor {
        // v1's `_certificate_refused` walks the exception chain for an `SSLCertVerificationError`.
        // The equivalent here is a rustls certificate verdict, and it is a *variant*, so the walk is
        // on types: no error text is matched, which is what the seam's own doc asks for.
        if let Some(tls) = error.downcast_ref::<rustls::Error>() {
            let refused = matches!(tls, rustls::Error::InvalidCertificate(_));
            return (TransportKind::Tls, refused);
        }

        if let Some(io) = error.downcast_ref::<std::io::Error>()
            && io.kind() == std::io::ErrorKind::ConnectionRefused
        {
            return (TransportKind::Unreachable, false);
        }

        // `std::io::Error` does not override `Error::source()`, so a payload wrapped in one answers
        // `None` and a plain walk stops blind -- measured: `io::Error::other("deep").source()` is
        // `None` while its `to_string()` prints `deep`. The payload is only reachable through
        // `get_ref()`, so this descends that first and falls back to `source()`. Without the
        // detour every certificate failure arrives as `Unreachable` and v1's separate self-signed
        // console sentence (`unifi_rest_handler.py:194-203`) can never fire.
        cursor = match error
            .downcast_ref::<std::io::Error>()
            .and_then(std::io::Error::get_ref)
        {
            Some(inner) => Some(inner as &(dyn std::error::Error + 'static)),
            None => error.source(),
        };
    }

    (TransportKind::Unreachable, false)
}

/// The client's error, as the seam's.
fn classify(error: Error) -> TransportError {
    match error {
        Error::Connection(connection) => {
            let (kind, cert_refused) = kind_of(connection.is_timeout(), connection.source());
            let message = connection.to_string();
            if cert_refused {
                TransportError::new(kind, message).cert_refused()
            } else {
                TransportError::new(kind, message)
            }
        }
        // A non-2xx only arrives here if a caller asked the client to insist on one; the seam's
        // contract is that a status is an answer, not a failure, so it is reported as itself.
        Error::Status(response) => TransportError::new(
            TransportKind::Other,
            format!("HTTP {}", response.status().as_u16()),
        ),
        Error::Invalid(invalid) => TransportError::new(TransportKind::Other, invalid.to_string()),
        Error::Decode(decode) => TransportError::new(TransportKind::Other, decode.to_string()),
        // The enum is `#[non_exhaustive]`, so a future variant must not be a compile error here:
        // an unclassified failure is `Other`, which v1 also has no line for.
        _ => TransportError::new(TransportKind::Other, "the request failed".to_owned()),
    }
}

/// The production [`HttpFetch`].
///
/// Stateless: one value is shared as an `Arc` by every capability, exactly as v1 shares one
/// `requests.Session` per handler. Held as a unit struct rather than a `fn` pointer because the
/// seam is a trait object, and because the day this needs a pool or a proxy is the day it wants
/// somewhere to put it.
pub struct Requests;

impl Requests {
    /// The grace added to a request's own timeout before the bridge gives up on it.
    ///
    /// The client bounds the whole exchange with `HttpRequest::timeout`, so this only has to
    /// cover the handover into this runtime and back. Two seconds is generous for a thread hop
    /// and small enough that a wedged bridge cannot masquerade as a slow server for long.
    const HOP_GRACE: Duration = Duration::from_secs(2);

    #[must_use]
    pub fn new() -> Self {
        Self
    }
}

impl Default for Requests {
    fn default() -> Self {
        Self::new()
    }
}

impl HttpFetch for Requests {
    fn send(&self, request: &HttpRequest) -> Result<HttpReply, TransportError> {
        let Some(verb) = wire(request.method) else {
            return Err(TransportError::new(
                TransportKind::Other,
                "the seam was asked for a verb it cannot spell",
            ));
        };
        let mut outbound = client::request(verb, request.url.clone());

        for (name, value) in &request.headers {
            // v1 hands `requests` a dict of strings; a non-string here would be `str()`-coerced
            // there, which for a JSON value means its own text. `as_str()` only, because a header
            // whose value is an object is a bug upstream of this line, not something to render.
            let text = match value {
                Value::String(text) => text.clone(),
                Value::Null => continue,
                other => other.to_string(),
            };
            outbound = outbound.header(name, text);
        }

        if let Some(cookies) = cookie_header(&request.cookies) {
            outbound = outbound.header("Cookie", cookies);
        }

        // Body precedence is v1's, not the client's: `requests` sends whichever of `json=`,
        // `data=` was given, and the seam's call sites give exactly one. `raw` is checked first
        // because a DAV request carries XML in it and a wrongly-serialised `json` field would
        // otherwise win.
        if let Some(raw) = &request.raw {
            outbound = outbound.body(raw.text.clone(), raw.content_type.as_str());
        } else if let Some(json) = &request.json {
            outbound = outbound.json(json);
        } else if let Some(form) = &request.form {
            outbound = outbound.form(form);
        }

        outbound = outbound.timeout(request.timeout);

        if !request.verify_ssl {
            // UniFi consoles ship self-signed certificates and v1 disables verification for them
            // (`unifi_rest_handler.py`, `verify=False`). Scoped to this request rather than to the
            // shared client, so a calendar fetch cannot inherit a console's leniency.
            outbound = outbound
                .configure_transport(|transport| transport.danger_accept_invalid_certs(true));
        }

        // The future is *built* here and polled inside the bridge, which is what lets the
        // client find the application context it insists on: the bridge re-enters the context
        // captured from this thread before polling.
        let budget = request.timeout + Self::HOP_GRACE;
        // Two halves, because the future's own answer is a `Result` too: the outer failure is
        // this bridge giving up, the inner one is the server or the socket refusing. Folding them
        // into one `?` would report a refused connection as a bridge fault and lose the kind.
        let response = super::bridge::call(outbound.send(), budget)
            .map_err(|error| TransportError::new(TransportKind::Other, error.to_string()))?
            .map_err(classify)?;

        let headers = response.headers();
        let mut names = HashMap::new();
        for (name, _) in headers.iter() {
            let key = name.as_str().to_owned();
            if names.contains_key(&key) {
                continue;
            }
            let values = headers
                .get_all(name.as_str())
                .iter()
                .map(|value| value.to_str().unwrap_or_default().to_owned())
                .collect::<Vec<_>>();
            names.insert(key.clone(), join(values));
        }

        let text = response.text().into_owned();

        let mut cookies = HashMap::new();
        for value in headers.get_all("set-cookie") {
            if let Some((name, cookie)) = set_cookie_name_value(value.to_str().unwrap_or_default())
            {
                cookies.insert(name, cookie);
            }
        }

        Ok(HttpReply {
            status: response.status().as_u16(),
            body: body_value(&text),
            text,
            cookies,
            headers: names,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request() -> HttpRequest {
        HttpRequest::new(
            Method::Get,
            "https://box.example".into(),
            Duration::from_secs(5),
        )
    }

    #[test]
    fn the_dav_verbs_reach_the_wire_as_themselves() {
        for (method, name) in [
            (Method::Get, "GET"),
            (Method::Post, "POST"),
            (Method::Patch, "PATCH"),
            (Method::Put, "PUT"),
            (Method::Delete, "DELETE"),
            (Method::Propfind, "PROPFIND"),
            (Method::Report, "REPORT"),
        ] {
            assert_eq!(
                wire(method).map(|verb| verb.as_str().to_owned()),
                Some(name.to_owned()),
                "{method:?} must reach the wire as {name}"
            );
        }
    }

    #[test]
    fn cookies_are_rendered_in_a_stable_order() {
        let mut cookies = HashMap::new();
        cookies.insert("TICKET".to_owned(), "abc".to_owned());
        cookies.insert("sess".to_owned(), "1".to_owned());
        cookies.insert("XSRF-TOKEN".to_owned(), "z".to_owned());

        assert_eq!(
            cookie_header(&cookies).unwrap_or_default(),
            "TICKET=abc; XSRF-TOKEN=z; sess=1"
        );
        assert_eq!(cookie_header(&HashMap::new()), None);
    }

    #[test]
    fn a_set_cookie_line_keeps_only_its_name_and_value() {
        assert_eq!(
            set_cookie_name_value(
                "TICKET=opaquel7; Expires=Wed, 21 Oct 2026 07:28:00 GMT; HttpOnly"
            ),
            Some(("TICKET".into(), "opaquel7".into()))
        );
        // Max-Age must not be mistaken for the value, and an empty name is not a cookie.
        assert_eq!(
            set_cookie_name_value("sess=; Max-Age=0").unwrap_or_default(),
            ("sess".into(), String::new())
        );
        assert_eq!(set_cookie_name_value("; path=/"), None);
        assert_eq!(set_cookie_name_value("no-equals-sign"), None);
        assert_eq!(set_cookie_name_value("=orphan"), None);
    }

    #[test]
    fn a_body_that_is_not_json_is_a_body_and_not_an_error() {
        assert_eq!(body_value("<multistatus/>"), Value::Null);
        assert_eq!(body_value(""), Value::Null);
        assert_eq!(
            body_value(r#"{"ok":true}"#),
            serde_json::json!({"ok": true})
        );
    }

    #[test]
    fn a_timeout_is_a_timeout_whatever_it_blames() {
        let io = std::io::Error::new(std::io::ErrorKind::ConnectionRefused, "refused");
        assert_eq!(kind_of(true, Some(&io)), (TransportKind::Timeout, false));
    }

    #[test]
    fn a_certificate_verdict_is_marked_as_a_refused_certificate() {
        let tls = rustls::Error::InvalidCertificate(rustls::CertificateError::Expired);
        let wrapped = std::io::Error::other(tls);

        let (kind, refused) = kind_of(false, Some(&wrapped));
        assert_eq!(kind, TransportKind::Tls);
        assert!(refused, "the console's own sentence depends on this flag");

        // A TLS failure that is not a verdict stays plain TLS: v1 leaves it to propagate as
        // itself, because https at a plain-http port is not a certificate question.
        let other = std::io::Error::other(rustls::Error::NoCertificatesPresented);
        assert_eq!(kind_of(false, Some(&other)), (TransportKind::Tls, false));
    }

    #[test]
    fn a_verdict_still_reads_when_the_chain_is_deeper_than_one_link() {
        // Two `io::Error` links, which is the shape a connector's chain actually has.
        let inner = std::io::Error::other(rustls::Error::InvalidCertificate(
            rustls::CertificateError::UnknownIssuer,
        ));
        let outer = std::io::Error::other(inner);

        assert_eq!(kind_of(false, Some(&outer)), (TransportKind::Tls, true));
    }

    #[test]
    fn a_refused_socket_is_unreachable_and_not_a_certificate() {
        let io = std::io::Error::new(std::io::ErrorKind::ConnectionRefused, "refused");
        assert_eq!(
            kind_of(false, Some(&io)),
            (TransportKind::Unreachable, false)
        );

        // DNS, and everything else that is not a timeout, joins it: v1 has one line for both.
        let io = std::io::Error::other("no such host");
        assert_eq!(
            kind_of(false, Some(&io)),
            (TransportKind::Unreachable, false)
        );
        assert_eq!(kind_of(false, None), (TransportKind::Unreachable, false));
    }

    #[test]
    fn the_hop_budget_covers_the_callers_timeout_and_little_more() {
        // Without this, a call whose client never answers would park an application worker for
        // the default budget rather than for the timeout the caller asked for.
        assert!(Requests::HOP_GRACE < Duration::from_secs(5));
        let short = HttpRequest::new(Method::Get, "https://x".into(), Duration::from_millis(50));
        assert_eq!(
            short.timeout + Requests::HOP_GRACE,
            Duration::from_millis(2_050)
        );
    }

    #[test]
    fn repeated_headers_arrive_joined_as_one_value() {
        assert_eq!(join(vec!["a=1".into(), "b=2".into()]), "a=1, b=2");
        assert_eq!(join(vec!["only".into()]), "only");
        assert_eq!(join(Vec::new()), "");
    }

    /// The seam is a trait object, and that is the whole reason it is synchronous. Pinned because
    /// the day someone makes `HttpFetch::send` an `async fn` the crate stops compiling in six
    /// files that hold `Arc<dyn HttpFetch>`.
    #[test]
    fn the_transport_is_still_shareable_as_a_trait_object() {
        let seam: std::sync::Arc<dyn HttpFetch> = std::sync::Arc::new(Requests::new());
        let again = std::sync::Arc::clone(&seam);

        // Not a network assertion: a bad URL must fail as a value, and both callers must be able
        // to see the same kind of failure. If this ever reached a socket the assertion would be
        // about the network instead of about the shape.
        let broken = request();
        let broken = HttpRequest {
            url: "not a url".into(),
            timeout: Duration::from_millis(400),
            ..broken
        };

        let first = seam.send(&broken);
        let second = again.send(&broken);
        assert!(first.is_err() && second.is_err());
        assert_eq!(
            second.err().map(|error| error.kind),
            Some(TransportKind::Other),
            "a malformed URL is the caller's mistake, not the host's"
        );
    }
}
