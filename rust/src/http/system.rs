use crate::dto::contract::network::{NetworkState, NetworkUpdate, NetworkUpdateResult};
use crate::dto::contract::observability_errors::{ErrorsList, LogError};
use crate::dto::contract::observability_records::RecordsPage;
use crate::dto::contract::observability_tools::{ToolUsage, ToolUsageList};
use crate::dto::contract::setting::{Setting, SettingWrite};
use crate::dto::contract::system_status::SystemStatus;
use crate::dto::contract::write_queue::WriteQueueStats;
use crate::dto::query::listing::Listing;
use crate::dto::query::system::{RecordsQuery, TokenUsageQuery};
use crate::http::rest;
use laravel::db::{self, AnyRow};
use laravel::prelude::*;
use serde_json::{Value, json};
use std::collections::HashMap;

const RECORDS_LIMIT: i64 = 250;
const HOUR: &str = "%Y-%m-%dT%H:00:00";
const DAY: &str = "%Y-%m-%d";

pub async fn status(Query(_listing): Query<Listing>) -> laravel::Result<Json<SystemStatus>> {
    // v1 `SystemStatusResource.get` (`backend/api/system.py:195-236`) is half
    // MemoryStore and half SQLite: `store.ping()` and
    // `len(store.keys("working_memory:*"))` fill `memory.working_memory_keys`, the
    // `memory_store_error` field and the `ok`/`degraded` verdict; only
    // `storage.graph` / `storage.map` are SQLite counts. Blocked on the MemoryStore
    // connection layer — this crate has no such module (`src/lib.rs` has no services).
    laravel::abort!(501, "GET /api/system/status is not implemented");
}

/// `GET /api/system/observability/records` — the Brain's memory index. v1 tip
/// `api/system.py:197-248` + `MemoryRow.records_page` (`models/memory.py`): one
/// page of `memories`, newest `happened_on` first, `LIKE … ESCAPE` over line and
/// body plus an `EXISTS` over `memory_keywords`, and `LIMIT limit + 1` to learn
/// `has_more` rather than counting. Keywords and link pointers ride along as raw
/// dicts. Rebuilt here for decision row 43 = B (8 Dec): the old handler paged
/// `memory_graph` / `memory_map`, both deleted upstream.
pub async fn records(Query(query): Query<RecordsQuery>) -> laravel::Result<Json<RecordsPage>> {
    let offset = query.offset()?;

    let q: String = query
        .q
        .unwrap_or_default()
        .trim()
        .chars()
        .take(200)
        .collect();
    let limit = RECORDS_LIMIT;
    let fetch = limit + 1;
    let cap = usize::try_from(limit).unwrap_or(usize::MAX);

    let rows = if q.is_empty() {
        db::query!(
            "SELECT id, happened_on, line, body FROM memories
                ORDER BY happened_on DESC, id DESC LIMIT {fetch} OFFSET {offset}"
        )
        .select()
        .await?
    } else {
        let escaped = q
            .replace('\\', "\\\\")
            .replace('%', "\\%")
            .replace('_', "\\_");
        let first = format!("%{escaped}%");
        let second = first.clone();
        let third = first.clone();
        // Bound, not literal: `query!` reads `'\'` as an unterminated SQL quote.
        let escape = "\\";

        db::query!(
            "SELECT id, happened_on, line, body FROM memories
                WHERE (line LIKE {first} ESCAPE {escape}
                    OR body LIKE {second} ESCAPE {escape}
                    OR EXISTS (SELECT 1 FROM memory_keywords k
                        WHERE k.memory_id = memories.id
                          AND k.keyword LIKE {third} ESCAPE {escape}))
                ORDER BY happened_on DESC, id DESC LIMIT {fetch} OFFSET {offset}"
        )
        .select()
        .await?
    };

    let has_more = rows.len() > cap;
    let page = &rows[..rows.len().min(cap)];

    let ids: Vec<i64> = page.iter().map(|row| number(row, "id")).collect();
    let ids_json = serde_json::to_string(&ids).unwrap_or_else(|_| "[]".to_string());

    let mut keywords: HashMap<i64, Vec<String>> = HashMap::new();

    for row in db::query!(
        "SELECT memory_id, keyword FROM memory_keywords
            WHERE memory_id IN (SELECT value FROM json_each({ids_json}))
            ORDER BY keyword"
    )
    .select()
    .await?
    {
        keywords
            .entry(number(&row, "memory_id"))
            .or_default()
            .push(text(&row, "keyword"));
    }

    let mut links_out: HashMap<i64, Vec<Value>> = HashMap::new();

    for row in db::query!(
        "SELECT l.from_id AS from_id, m.id AS id, m.happened_on AS happened_on,
            m.line AS line
         FROM memory_links l JOIN memories m ON m.id = l.to_id
         WHERE l.from_id IN (SELECT value FROM json_each({ids_json}))
         ORDER BY m.happened_on DESC, m.id DESC"
    )
    .select()
    .await?
    {
        links_out
            .entry(number(&row, "from_id"))
            .or_default()
            .push(pointer(&row));
    }

    let mut linked_from: HashMap<i64, Vec<Value>> = HashMap::new();

    for row in db::query!(
        "SELECT l.to_id AS to_id, m.id AS id, m.happened_on AS happened_on,
            m.line AS line
         FROM memory_links l JOIN memories m ON m.id = l.from_id
         WHERE l.to_id IN (SELECT value FROM json_each({ids_json}))
         ORDER BY m.happened_on DESC, m.id DESC"
    )
    .select()
    .await?
    {
        linked_from
            .entry(number(&row, "to_id"))
            .or_default()
            .push(pointer(&row));
    }

    let rows = page
        .iter()
        .map(|row| {
            let id = number(row, "id");

            json!({
                "id": id,
                "happened_on": text(row, "happened_on"),
                "line": text(row, "line"),
                "body": text(row, "body"),
                "keywords": keywords.remove(&id).unwrap_or_default(),
                "links_out": links_out.remove(&id).unwrap_or_default(),
                "linked_from": linked_from.remove(&id).unwrap_or_default(),
            })
        })
        .collect();

    Ok(Json(RecordsPage {
        generated_at: rest::utc_now(),
        rows,
        offset,
        limit,
        returned: i64::try_from(page.len()).unwrap_or(i64::MAX),
        has_more,
    }))
}

fn pointer(row: &AnyRow) -> Value {
    json!({
        "id": number(row, "id"),
        "happened_on": text(row, "happened_on"),
        "line": text(row, "line"),
    })
}

fn text(row: &AnyRow, column: &str) -> String {
    row.try_get::<Option<String>>(column)
        .ok()
        .flatten()
        .unwrap_or_default()
}

fn number(row: &AnyRow, column: &str) -> i64 {
    row.try_get::<Option<i64>>(column)
        .ok()
        .flatten()
        .unwrap_or(0)
}

pub async fn tools(Query(_listing): Query<Listing>) -> laravel::Result<Json<ToolUsageList>> {
    let rows = db::query!(
        "SELECT tool_name, COUNT(*) AS count, MAX(created_at) AS last_used_at FROM tool_calls
            WHERE tool_name NOT IN ('compaction', 'tool_compaction', 'trail_compaction', 'chat_history_compactor', 'thinking')
            GROUP BY tool_name ORDER BY last_used_at DESC"
    )
    .select()
    .await?;

    let tools = rows
        .iter()
        .map(|row| ToolUsage {
            tool_name: text(row, "tool_name"),
            count: number(row, "count"),
            last_used_at: text(row, "last_used_at"),
        })
        .collect();

    Ok(Json(ToolUsageList {
        generated_at: rest::utc_now(),
        tools,
    }))
}

pub async fn token_usage(Query(query): Query<TokenUsageQuery>) -> laravel::Result<Json<Value>> {
    let window = query.window.unwrap_or_else(|| "day".to_string());

    let (format, since) = match window.as_str() {
        "hour" => (HOUR, "-1 hour"),
        "day" => (HOUR, "-1 day"),
        "week" => (DAY, "-7 days"),
        "month" => (DAY, "-30 days"),
        "lifetime" => (DAY, ""),
        _ => laravel::abort!(
            422,
            "Invalid window '{window}'. Use: day, hour, lifetime, month, week"
        ),
    };

    let kind = query
        .type_
        .filter(|value| !value.is_empty())
        .unwrap_or_default();

    let rows = db::query!(
        "SELECT strftime({format}, created_at) AS bucket, type, model, provider,
            SUM(tokens_input) AS tokens_input, SUM(tokens_output) AS tokens_output,
            SUM(tokens_cache_read) AS tokens_cache_read, SUM(tokens_cache_create) AS tokens_cache_create,
            SUM(tokens_thinking) AS tokens_thinking
        FROM llm_call_log
        WHERE ({since} = '' OR created_at >= datetime('now', {since})) AND ({kind} = '' OR type = {kind})
        GROUP BY bucket, type, model, provider ORDER BY bucket DESC"
    )
    .select()
    .await?;

    let entries = rows
        .iter()
        .map(|row| {
            json!({
                "bucket": text(row, "bucket"),
                "type": text(row, "type"),
                "model": text(row, "model"),
                "provider": text(row, "provider"),
                "tokens_input": number(row, "tokens_input"),
                "tokens_output": number(row, "tokens_output"),
                "tokens_cache_read": number(row, "tokens_cache_read"),
                "tokens_cache_create": number(row, "tokens_cache_create"),
                "tokens_thinking": number(row, "tokens_thinking"),
            })
        })
        .collect::<Vec<Value>>();

    let summary = summarize(&entries, &kind).await?;

    Ok(Json(json!({
        "generated_at": rest::utc_now(),
        "window": window,
        "summary": summary,
        "entries": entries,
    })))
}

async fn summarize(entries: &[Value], kind: &str) -> laravel::Result<Value> {
    let total = |name: &str| -> i64 {
        entries
            .iter()
            .map(|entry| entry.get(name).and_then(Value::as_i64).unwrap_or(0))
            .sum()
    };

    let input = total("tokens_input");
    let output = total("tokens_output");
    let cache_read = total("tokens_cache_read");
    let cache_create = total("tokens_cache_create");
    let thinking = total("tokens_thinking");

    let has_cache_data = cache_read + cache_create > 0;
    let prompt_total = input + cache_read;

    let cache_hit_pct = if !has_cache_data {
        Value::Null
    } else if prompt_total > 0 {
        let pct = cache_read as f64 / prompt_total as f64 * 100.0;
        json!((pct * 10.0).round() / 10.0)
    } else {
        json!(0.0)
    };

    let mut models: Vec<(String, i64)> = Vec::new();

    for entry in entries {
        let model = entry
            .get("model")
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty())
            .unwrap_or("unknown")
            .to_string();

        let spent = entry
            .get("tokens_input")
            .and_then(Value::as_i64)
            .unwrap_or(0)
            + entry
                .get("tokens_output")
                .and_then(Value::as_i64)
                .unwrap_or(0);

        match models.iter_mut().find(|(name, _)| *name == model) {
            Some((_, sum)) => *sum += spent,
            None => models.push((model, spent)),
        }
    }

    let row = db::query!(
        "SELECT COALESCE(SUM(tokens_input + tokens_output + tokens_cache_read + tokens_cache_create + tokens_thinking), 0) AS total
        FROM llm_call_log WHERE created_at >= date('now') AND ({kind} = '' OR type = {kind})"
    )
    .select_one()
    .await?;

    Ok(json!({
        "total_tokens": input + output + cache_read + cache_create + thinking,
        "cache_hit_pct": cache_hit_pct,
        "tokens_today": row.as_ref().map_or(0, |row| number(row, "total")),
        "most_active_model": models
            .iter()
            .max_by_key(|(name, spent)| (*spent, std::cmp::Reverse(name)))
            .map_or(Value::Null, |(name, _)| Value::String(name.clone())),
    }))
}

pub async fn world_state(Query(_listing): Query<Listing>) -> laravel::Result<Json<Value>> {
    // v1 returns `TelemetryService.read().as_dict()` under `inputs.telemetry` plus
    // `rendered` = `PromptService.locale_line()` (`backend/api/system.py:366-388`) —
    // an opaque, service-owned body. Neither the telemetry store nor the prompt
    // service is ported, and that shape is theirs to define, not ours to invent.
    laravel::abort!(
        501,
        "GET /api/system/observability/world-state is not implemented"
    );
}

pub async fn write_queue(
    Query(_listing): Query<Listing>,
) -> laravel::Result<Json<WriteQueueStats>> {
    // v1 `get_write_queue().get_stats()` (`backend/api/system.py:391-409`) reads the
    // in-process write-queue worker's live counters. There is no write queue in this
    // crate, and it is process state rather than a table, so nothing is computable here.
    laravel::abort!(
        501,
        "GET /api/system/observability/write-queue is not implemented"
    );
}

/// v1 `utils.logger.LOG_FILE_PATH` (`backend/utils/logger.py:52`) — the JSON log
/// file the error view tails. The Rust logger is not ported yet, so until it
/// writes this path the endpoint answers an empty list, which is byte for byte
/// what v1 answers when the file is missing (`_tail_error_lines` swallows the
/// `OSError`).
const LOG_FILE: &str = "/tmp/chalie.log";

/// v1 `_LOG_TAIL_BYTES`, `_ERROR_LEVELS` and `_ERROR_CAP` (`api/system.py:66-69`):
/// a 256 KB tail read that never loads the whole file, ERROR/CRITICAL only, at
/// most 200 entries.
const LOG_TAIL_BYTES: u64 = 256 * 1024;
const ERROR_CAP: usize = 200;

pub async fn errors(Query(_listing): Query<Listing>) -> laravel::Result<Json<ErrorsList>> {
    Ok(Json(ErrorsList {
        generated_at: rest::utc_now(),
        errors: tail_errors(),
    }))
}

/// v1 `_tail_error_lines` (`api/system.py:442-477`): the newest 256 KB of the log,
/// ERROR/CRITICAL entries reversed to newest-first and capped at 200. A missing
/// or unreadable file answers empty, and a line that is not JSON is skipped — a
/// corrupt log is never a 500.
fn tail_errors() -> Vec<LogError> {
    use std::io::{Read, Seek, SeekFrom};

    let Ok(mut file) = std::fs::File::open(LOG_FILE) else {
        return Vec::new();
    };

    let Ok(meta) = file.metadata() else {
        return Vec::new();
    };

    let mut tail = Vec::new();

    if meta.len() > LOG_TAIL_BYTES {
        // v1 seeks to `size - 256 KB` and then discards one whole line, because
        // the offset usually lands mid-entry. A tail with no newline in it is a
        // partial entry alone, so v1 serves nothing — and neither do we.
        if file
            .seek(SeekFrom::Start(meta.len() - LOG_TAIL_BYTES))
            .is_err()
        {
            return Vec::new();
        }

        if file.read_to_end(&mut tail).is_err() {
            return Vec::new();
        }

        let Some(cut) = tail.iter().position(|byte| *byte == b'\n') else {
            return Vec::new();
        };

        tail = tail[cut + 1..].to_vec();
    } else if file.read_to_end(&mut tail).is_err() {
        return Vec::new();
    }

    let mut errors = Vec::new();

    for line in tail.split(|byte| *byte == b'\n') {
        // v1 opens the file with `errors="replace"`, so undecodable bytes are
        // kept as U+FFFD rather than dropping the entry.
        let Ok(entry) = serde_json::from_str::<Value>(&String::from_utf8_lossy(line)) else {
            continue;
        };

        let level = entry
            .get("level")
            .and_then(Value::as_str)
            .unwrap_or_default();

        if level != "ERROR" && level != "CRITICAL" {
            continue;
        }

        errors.push(LogError {
            timestamp: field(&entry, "timestamp"),
            message: field(&entry, "message"),
        });
    }

    errors.reverse();
    errors.truncate(ERROR_CAP);
    errors
}

/// v1 `entry.get("timestamp", "")` / `entry.get("message", "")`: a key that is
/// absent, null or not a string reads as the empty string.
fn field(entry: &Value, name: &str) -> String {
    entry
        .get(name)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned()
}

pub async fn setting_get(Params(key): Params<String>) -> laravel::Result<Json<Setting>> {
    // v1 wraps the whole read in `try/except Exception` and answers 500
    // "Failed to get setting" for ANY failure, a sealed vault included
    // (`backend/api/system.py:481-491` + `models/setting.py:94-95`, which re-raises
    // `VaultLockedError` rather than swallowing it). A missing key is NOT a failure:
    // v1 returns the DTO with `value: null`.
    let value = match rest::setting_get(&key).await {
        Ok(value) => value.map_or(Value::Null, Value::String),
        Err(_) => laravel::abort!(500, "Failed to get setting"),
    };

    Ok(Json(Setting { key, value }))
}

pub async fn setting_put(
    Params(key): Params<String>,
    Valid(body): Valid<SettingWrite>,
) -> laravel::Result<Json<Setting>> {
    // v1 `api/system.py:497-513`: a falsey value deletes the row, anything else is
    // written through `Setting.set` — which seals the value into `encrypted_value`
    // when the row is marked sensitive and re-raises a vault error, and the resource
    // turns ANY failure into 500 "Failed to save setting". The echo of the incoming
    // value is v1's: `return Setting(key=key, value=value or None)`.
    if falsey(&body.value) {
        if db::query!("DELETE FROM settings WHERE key = {key}")
            .delete()
            .await
            .is_err()
        {
            laravel::abort!(500, "Failed to save setting");
        }

        return Ok(Json(Setting {
            key,
            value: Value::Null,
        }));
    }

    let value = match &body.value {
        Value::String(text) => text.clone(),
        other => other.to_string(),
    };

    if rest::setting_put(&key, &value).await.is_err() {
        laravel::abort!(500, "Failed to save setting");
    }

    Ok(Json(Setting {
        key,
        value: body.value,
    }))
}

fn falsey(value: &Value) -> bool {
    match value {
        Value::Null => true,
        Value::Bool(flag) => !flag,
        Value::String(text) => text.is_empty(),
        Value::Number(number) => number.as_f64().is_some_and(|value| value == 0.0),
        Value::Array(items) => items.is_empty(),
        Value::Object(fields) => fields.is_empty(),
    }
}

/// v1 `Setting::SSL_ENABLED` / `Setting::DEPLOYMENT_DOMAIN` — the two
/// non-sensitive keys the serving path re-reads at boot.
const SSL_ENABLED: &str = "ssl_enabled";
const DEPLOYMENT_DOMAIN: &str = "deployment_domain";

/// v1 `FileMapperService.get_ssl_cert_path` / `get_ssl_key_path` — the uploaded
/// TLS pair, kept 0600 in the same `secure/` directory `vault::backup_dir()`
/// already owns.
const SSL_CERT: &str = "ssl_cert.pem";

/// v1 `NetworkResource.get`: the deployment domain the CORS allowlist is built
/// from plus whether TLS is switched on and a certificate is actually on file.
/// A missing setting is the empty string, never a 404.
pub async fn network_get() -> laravel::Result<Json<NetworkState>> {
    let deployment_domain = rest::setting_get(DEPLOYMENT_DOMAIN)
        .await?
        .unwrap_or_default();

    // v1 `Setting.get_bool`: True only for the stored literal 'true'.
    let ssl_enabled = rest::setting_get(SSL_ENABLED)
        .await?
        .is_some_and(|value| value == "true");

    Ok(Json(NetworkState {
        deployment_domain,
        ssl_enabled,
        ssl_cert_present: secure_dir().join(SSL_CERT).is_file(),
    }))
}

fn secure_dir() -> std::path::PathBuf {
    crate::vault::backup_dir()
}

pub async fn network_put(
    Valid(_body): Valid<NetworkUpdate>,
) -> laravel::Result<Json<NetworkUpdateResult>> {
    // Three primitives short. v1 `NetworkResource.put` (`backend/api/system.py:566-604`):
    // (1) the body is a multipart FORM carrying two uploads — `expects(NetworkUpdate,
    // source="form")` with `FileStorage` fields, written 0600 from creation by
    // `_save_secure` (`:517-523`); (2) the pair is installed only once
    // `ssl.SSLContext(PROTOCOL_TLS_SERVER).load_cert_chain()` accepts it (`:537`) — a
    // real X.509/keypair validator — and then only by atomic `os.replace` of `.tmp`
    // siblings; (3) `request_restart()` (`services/restart_service.py`), which has no
    // counterpart here. Writing the two settings alone would silently drop the upload.
    laravel::abort!(501, "PUT /api/system/network is not implemented");
}
