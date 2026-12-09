//! Provider fetcher with circuit breakers — v1 `backend/tools/search/fetcher.py` (310).
//!
//! Parallel provider calls (3 workers), per-provider timeouts and rate limits, a
//! consecutive-failure breaker per provider, and a DuckDuckGo fallback when the routed
//! providers answer nothing. The HTTP client and the DDG client are the two seams; the
//! breaker, the rate gate, the URL building, the result merging and the DDG shaping are
//! ported for real.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde_json::{Map, Value, json};

use crate::tools::base::ToolError;
use crate::tools::search::transformers::{SearchFormats, collapse_whitespace, transform};

/// v1 `_MAX_WORKERS` (`tools/search/fetcher.py:27`).
pub const MAX_WORKERS: usize = 3;

/// v1 `_BREAKER_THRESHOLD` (`tools/search/fetcher.py:36`): consecutive failures that trip.
pub const BREAKER_THRESHOLD: u32 = 3;

/// v1 `_BREAKER_RECOVERY_S` (`tools/search/fetcher.py:37`): seconds before a probe is allowed.
pub const BREAKER_RECOVERY: Duration = Duration::from_secs(60);

/// v1's `provider.get('timeout_seconds', 8)` (`tools/search/fetcher.py:157`).
pub const DEFAULT_TIMEOUT: f64 = 8.0;

/// v1's `min(limit, 10)` inside the endpoint template (`tools/search/fetcher.py:139`).
pub const LIMIT_CAP: usize = 10;

/// v1's `headers` default (`tools/search/fetcher.py:143`).
pub const USER_AGENT: &str = "Chalie/1.0 (cognitive-agent)";

/// v1's `limit = max(1, min(8, limit))` in the DDG fallback (`tools/search/fetcher.py:281`).
pub const DDG_LIMIT_MIN: usize = 1;
pub const DDG_LIMIT_MAX: usize = 8;

/// v1 `_DDG_TIME_RANGE_MAP` (`tools/search/fetcher.py:29`).
pub const DDG_TIME_RANGES: &[(&str, &str)] =
    &[("day", "d"), ("week", "w"), ("month", "m"), ("year", "y")];

#[must_use]
pub fn ddg_time_range(range: &str) -> Option<&'static str> {
    DDG_TIME_RANGES
        .iter()
        .find(|(name, _)| *name == range)
        .map(|(_, code)| *code)
}

/// A row of the `providers` table — v1 passes these around as dicts
/// (`tools/search/fetcher.py:118-158`); the fields named here are exactly the keys v1 reads.
#[derive(Debug, Clone)]
pub struct Provider {
    pub name: String,
    pub endpoint_template: String,
    pub response_format: String,
    pub headers_json: Option<String>,
    pub timeout_seconds: f64,
    pub request_delay_seconds: f64,
    pub rate_limit_per_second: Option<f64>,
}

impl Provider {
    #[must_use]
    pub fn from_row(row: &Value) -> Self {
        Provider {
            name: row
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
            endpoint_template: row
                .get("endpoint_template")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
            response_format: row
                .get("response_format")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
            headers_json: row
                .get("headers_json")
                .and_then(Value::as_str)
                .map(String::from),
            timeout_seconds: row
                .get("timeout_seconds")
                .and_then(Value::as_f64)
                .unwrap_or(DEFAULT_TIMEOUT),
            request_delay_seconds: row
                .get("request_delay_seconds")
                .and_then(Value::as_f64)
                .unwrap_or(0.0),
            rate_limit_per_second: row.get("rate_limit_per_second").and_then(Value::as_f64),
        }
    }

    /// v1 `provider.get('headers_json')` parsed and merged, with a bad JSON blob
    /// ignored rather than fatal (`tools/search/fetcher.py:144-150`).
    #[must_use]
    pub fn headers(&self) -> Vec<(String, String)> {
        let mut headers = vec![("User-Agent".to_string(), USER_AGENT.to_string())];
        let extra: HashMap<String, String> = self
            .headers_json
            .as_deref()
            .and_then(|raw| serde_json::from_str(raw).ok())
            .unwrap_or_default();
        headers.extend(extra);
        headers
    }

    /// v1 `_enforce_rate_limit`'s effective delay: the mandatory `request_delay_seconds`
    /// (ArXiv's 3 s) or `1/rate_limit_per_second`, whichever is larger (`tools/search/fetcher.py:100-108`).
    #[must_use]
    pub fn delay(&self) -> f64 {
        let rate = self
            .rate_limit_per_second
            .filter(|rate| *rate > 0.0)
            .map_or(0.0, |rate| 1.0 / rate);
        self.request_delay_seconds.max(rate)
    }
}

/// v1's breaker state (`tools/search/fetcher.py:33`, `:43-49`): `state` is derivable from the two
/// counters, so it is not stored — an open breaker is "at or past the threshold and
/// still inside the recovery window".
#[derive(Debug, Default)]
struct Breaker {
    consecutive_failures: u32,
    opened_at: Option<Instant>,
}

/// The process-wide breaker table — v1's `_breakers` under an `RLock`
/// (`tools/search/fetcher.py:33-34`, `:52-95`).
#[derive(Default)]
pub struct Breakers {
    inner: Mutex<HashMap<String, Breaker>>,
}

impl Breakers {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// v1 `_is_breaker_open` (`tools/search/fetcher.py:52-61`). The recovery window lets one probe
    /// through: v1 reports the breaker closed but leaves the counter at the threshold,
    /// so a second failure re-opens it immediately.
    #[must_use]
    pub fn is_open(&self, name: &str) -> bool {
        let guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        match guard.get(name) {
            None => false,
            Some(breaker) if breaker.consecutive_failures < BREAKER_THRESHOLD => false,
            Some(breaker) => breaker
                .opened_at
                .is_some_and(|at| at.elapsed() < BREAKER_RECOVERY),
        }
    }

    /// v1 `_record_success` (`tools/search/fetcher.py:64-70`).
    pub fn record_success(&self, name: &str) {
        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let breaker = guard.entry(name.to_string()).or_default();
        breaker.consecutive_failures = 0;
        breaker.opened_at = None;
    }

    /// v1 `_record_failure` (`tools/search/fetcher.py:73-88`).
    pub fn record_failure(&self, name: &str) {
        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let breaker = guard.entry(name.to_string()).or_default();
        breaker.consecutive_failures += 1;
        if breaker.consecutive_failures >= BREAKER_THRESHOLD {
            breaker.opened_at = Some(Instant::now());
        }
    }
}

/// v1's `_last_call_times` under `_rate_lock` (`tools/search/fetcher.py:89`, `:97-121`).
#[derive(Default)]
pub struct RateGate {
    last: Mutex<HashMap<String, Instant>>,
}

impl RateGate {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// v1 `_enforce_rate_limit` (`tools/search/fetcher.py:93-118`): sleep out the remaining part of
    /// the provider's minimum interval, then stamp the call. Blocking is v1's own
    /// behaviour — a provider call is a blocking call (fork 15 in the style log).
    pub fn enforce(&self, provider: &Provider) {
        let delay = provider.delay();
        if delay <= 0.0 {
            return;
        }
        let mut guard = self.last.lock().unwrap_or_else(|e| e.into_inner());
        let now = Instant::now();
        let elapsed = guard
            .get(&provider.name)
            .map_or(Duration::ZERO, |last| last.elapsed());
        let wait = Duration::from_secs_f64(delay) - elapsed;
        guard.insert(provider.name.clone(), now);
        drop(guard);
        if elapsed < Duration::from_secs_f64(delay) {
            std::thread::sleep(wait);
        }
    }
}

/// A provider's answer — v1's `requests.Response`, narrowed to what this layer reads:
/// status-checked text, from which `json_gzip`/`json` formats parse and the XML formats
/// use as-is (`tools/search/fetcher.py:160-176`).
#[derive(Debug, Clone)]
pub struct Response {
    pub text: String,
}

/// The HTTP client. v1 uses `requests` with `allow_redirects=True`, `verify=True` and a
/// per-provider timeout, and retries once with verification off when the provider's
/// certificate is broken (`tools/search/fetcher.py:161-172` — the `noqa: S501` line).
///
/// Unimplemented: the crate has no HTTP client dependency yet. Owner: the providers
/// pass, the same one that owns the outbound model call; requested in
/// `rust/plan/agent-style-forks.md` row 24. An implementation must map v1's exception
/// classes onto `ToolError` codes: timeout → `ToolError::runtime`, a non-2xx status →
/// `ToolError::runtime`, a certificate failure → `ToolError::ssl`.
pub trait ProviderHttp: Send + Sync {
    fn get(
        &self,
        url: &str,
        headers: &[(String, String)],
        timeout: f64,
        verify: bool,
    ) -> Result<Response, ToolError>;
}

/// The DDG text client — v1's `ddgs.DDGS().text` (`tools/search/fetcher.py:283-293`).
///
/// Unimplemented: v1 shells the query through the `ddgs` package. Owner: the providers
/// pass. An implementation must raise `ToolError::rate_limited` for a DDG rate limit,
/// which `fetch_ddg_fallback` re-raises rather than swallowing.
pub trait DdgSearch: Send + Sync {
    fn text(
        &self,
        query: &str,
        max_results: usize,
        range: Option<&'static str>,
    ) -> Result<Vec<Value>, ToolError>;
}

/// v1 `provider['endpoint_template'].format(query=quote_plus(query), limit=...)`
/// (`tools/search/fetcher.py:135-139`).
#[must_use]
pub fn endpoint_url(provider: &Provider, query: &str, limit: usize) -> String {
    provider
        .endpoint_template
        .replace("{query}", &quote_plus(query))
        .replace("{limit}", &limit.min(LIMIT_CAP).to_string())
}

/// v1 `urllib.parse.quote_plus` (`tools/search/fetcher.py:137`) — spaces become `+`, everything
/// unsafe becomes `%XX`. The template encoder in `transformers.rs` is `quote`, which
/// sends `%20`: v1 uses the two deliberately, so they stay two functions.
#[must_use]
pub fn quote_plus(text: &str) -> String {
    let mut out = String::new();
    for byte in text.as_bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(*byte as char)
            }
            b' ' => out.push('+'),
            other => out.push_str(&format!("%{other:02X}")),
        }
    }
    out
}

/// v1 `_fetch_one` (`tools/search/fetcher.py:119-223`): breaker, rate limit, request, transform.
/// Every failure path records a failure and answers with no results — a provider that
/// is down is not an error for the agent.
#[must_use]
pub fn fetch_one(
    http: &dyn ProviderHttp,
    formats: &SearchFormats,
    breakers: &Breakers,
    gate: &RateGate,
    provider: &Provider,
    query: &str,
    limit: usize,
) -> Vec<Map<String, Value>> {
    if breakers.is_open(&provider.name) {
        return Vec::new();
    }
    gate.enforce(provider);

    let url = endpoint_url(provider, query, limit);
    let headers = provider.headers();
    let outcome = http
        .get(&url, &headers, provider.timeout_seconds, true)
        // v1's `except requests.exceptions.SSLError:` retry, verification off.
        .or_else(|error| {
            if error.is_ssl() {
                http.get(&url, &headers, provider.timeout_seconds, false)
            } else {
                Err(error)
            }
        });

    let response = match outcome {
        Ok(response) => response,
        Err(error) => {
            breakers.record_failure(&provider.name);
            log_search(&format!("provider={} error={}", provider.name, error));
            return Vec::new();
        }
    };

    // v1: `json_gzip` arrives already decompressed, and the XML formats are read as
    // text; only the JSON formats are parsed (`tools/search/fetcher.py:174-178`).
    let raw = match provider.response_format.as_str() {
        "atom_xml" | "rss_xml" => Value::String(response.text),
        _ => match serde_json::from_str::<Value>(&response.text) {
            Ok(raw) => raw,
            Err(error) => {
                breakers.record_failure(&provider.name);
                log_search(&format!(
                    "provider={} error=bad_json detail={error}",
                    provider.name
                ));
                return Vec::new();
            }
        },
    };

    match transform(
        formats,
        &provider.name,
        &provider.response_format,
        &raw,
        limit,
    ) {
        Ok(rows) => {
            breakers.record_success(&provider.name);
            rows
        }
        Err(error) => {
            breakers.record_failure(&provider.name);
            log_search(&format!("provider={} error={error}", provider.name));
            Vec::new()
        }
    }
}

/// v1 `fetch_providers` (`tools/search/fetcher.py:224-263`): the fan-out.
///
/// v1 uses a 3-worker `ThreadPoolExecutor` and merges with `as_completed`, which makes
/// the merged order non-deterministic between runs. Rust scopes the threads in chunks
/// of `MAX_WORKERS` and joins each chunk in provider order, so the same cap holds and
/// the merged order is stable — the fork is recorded (row 25).
#[must_use]
pub fn fetch_providers(
    http: Arc<dyn ProviderHttp>,
    formats: Arc<SearchFormats>,
    breakers: Arc<Breakers>,
    gate: Arc<RateGate>,
    providers: &[Provider],
    query: &str,
    limit: usize,
) -> Vec<Map<String, Value>> {
    if providers.is_empty() {
        return Vec::new();
    }
    // v1's single-provider short circuit: no pool overhead (`tools/search/fetcher.py:249-250`).
    if providers.len() == 1 {
        return fetch_one(
            http.as_ref(),
            formats.as_ref(),
            &breakers,
            &gate,
            &providers[0],
            query,
            limit,
        );
    }
    let mut all = Vec::new();
    for chunk in providers.chunks(MAX_WORKERS) {
        std::thread::scope(|scope| {
            let handles = chunk
                .iter()
                .map(|provider| {
                    let (http, formats, breakers, gate) = (
                        http.clone(),
                        formats.clone(),
                        breakers.clone(),
                        gate.clone(),
                    );
                    let (query, limit, name) = (query.to_string(), limit, provider.name.clone());
                    std::thread::Builder::new()
                        .name(format!("search-{name}"))
                        .spawn_scoped(scope, move || {
                            fetch_one(
                                http.as_ref(),
                                formats.as_ref(),
                                &breakers,
                                &gate,
                                provider,
                                &query,
                                limit,
                            )
                        })
                })
                .collect::<Result<Vec<_>, _>>()
                .unwrap_or_default();
            for handle in handles {
                all.extend(handle.join().unwrap_or_default());
            }
        });
    }
    all
}

/// v1 `_transform_ddg_results` (`tools/search/fetcher.py:264-283`): DDG's own keys to the standard
/// row, de-duplicated by url.
#[must_use]
pub fn transform_ddg_results(raw: &[Value]) -> Vec<Map<String, Value>> {
    let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
    raw.iter()
        .filter_map(|row| {
            let url = row
                .get("href")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .trim()
                .to_string();
            if url.is_empty() || !seen.insert(url.clone()) {
                return None;
            }
            let mut out = Map::new();
            out.insert(
                "title".into(),
                json!(
                    row.get("title")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .trim()
                ),
            );
            out.insert(
                "snippet".into(),
                json!(collapse_whitespace(
                    row.get("body").and_then(Value::as_str).unwrap_or_default()
                )),
            );
            out.insert("url".into(), json!(url));
            out.insert("provider".into(), json!("ddg"));
            out.insert("date".into(), Value::Null);
            Some(out)
        })
        .collect()
}

/// v1 `fetch_ddg_fallback` (`tools/search/fetcher.py:284-311`): the web-search fallback.
///
/// A DDG rate limit is the one thing that is NOT swallowed — v1 re-raises
/// `RateLimitException` so the caller can back off instead of concluding the web has
/// nothing.
pub fn fetch_ddg_fallback(
    ddg: &dyn DdgSearch,
    query: &str,
    limit: usize,
    range: Option<&'static str>,
) -> Result<Vec<Map<String, Value>>, ToolError> {
    let limit = limit.clamp(DDG_LIMIT_MIN, DDG_LIMIT_MAX);
    match ddg.text(query, limit, range) {
        Ok(raw) => Ok(transform_ddg_results(&raw)),
        Err(error) if error.is_rate_limited() => Err(error),
        Err(error) => {
            log_search(&format!("DDG fallback error: {error}"));
            Ok(Vec::new())
        }
    }
}

/// v1 logs through `logging.getLogger(__name__)`; v2 has no logger yet (fork 21).
fn log_search(_message: &str) {}
