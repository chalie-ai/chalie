//! Query-string DTOs. Every paginated one of them goes through the ONE pair of
//! helpers below, which reproduce v1's parse-then-clamp, including v1's 400s.
//!
//! A thread read pages differently — a turn window rather than a record window —
//! so it goes through [`positive`], the other v1 paging parser, which has no
//! clamp and no default at all.

pub mod blocked;
pub mod listing;
pub mod system;
pub mod threads;

/// What one v1 `int(request.args.get(name, default))` yields.
#[derive(Debug, Clone, Copy)]
enum Parsed {
    /// The parameter is absent — v1's `args.get(name, default)` default.
    Absent,
    /// Present but not an integer — v1's `ValueError`, which its callers answer
    /// with a 400 in their own words.
    Bad,
    /// The value, saturated to `i64`. v1's Python int is unbounded and is
    /// clamped afterwards, so an absurd value must be clamped, never rejected.
    Value(i64),
}

/// v1 parses every pagination argument with Python's `int()`:
/// `api/endpoint.py:314-316`, `api/actions/policies/blocked.py:37-39`,
/// `api/system.py:269-271`. So: surrounding whitespace is skipped, one leading
/// `+` or `-` is allowed, single `_` digit separators are allowed, and an empty
/// value raises. `Absent` is only ever a MISSING parameter.
fn v1_int(raw: Option<&str>) -> Parsed {
    let Some(text) = raw else {
        return Parsed::Absent;
    };

    let text = text.trim();
    let (negative, digits) = match text.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, text.strip_prefix('+').unwrap_or(text)),
    };

    // `^\d(_?\d)*$` — what Python's `int()` accepts after the sign: digits, with
    // at most one underscore between any two of them (no leading, trailing or
    // doubled underscore).
    let mut last_underscore = false;
    let mut seen_digit = false;
    for ch in digits.chars() {
        if ch == '_' {
            if !seen_digit || last_underscore {
                return Parsed::Bad;
            }
            last_underscore = true;
            continue;
        }
        if !ch.is_ascii_digit() {
            return Parsed::Bad;
        }
        last_underscore = false;
        seen_digit = true;
    }

    if !seen_digit {
        return Parsed::Bad;
    }

    let clean: String = digits.chars().filter(|ch| *ch != '_').collect();
    let wide = clean.parse::<i128>().unwrap_or(i128::MAX);
    let wide = if negative { -wide } else { wide };

    Parsed::Value(wide.clamp(i128::from(i64::MIN), i128::from(i64::MAX)) as i64)
}

/// v1 `PoliciesBlocked.get` (`api/actions/policies/blocked.py:36-41`): a `limit`
/// on its own, clamped `max(1, min(limit, max_limit))`, a malformed value
/// answered `400 "Invalid limit parameter"`.
///
/// The clamp has to live here: the framework clamps nothing of its own
/// (`laravel-rust-database-0.2.0/src/pagination/mod.rs:65,83` — `MAX_ROWS =
/// i64::MAX`, `MAX_PAGE = u32::MAX`, `per_page` only ever gets `.max(1)`) and its
/// query derive is deliberately lenient, falling back to the field default for a
/// value it cannot read (`laravel-rust-http-macros-0.2.0/src/query.rs:1`), so a
/// malformed argument can only be caught after extraction.
pub fn limit_only(
    limit: Option<&str>,
    default_limit: i64,
    max_limit: u32,
    message: &str,
) -> laravel::Result<u32> {
    let limit = match v1_int(limit) {
        Parsed::Absent => default_limit,
        Parsed::Bad => laravel::abort!(400, message),
        Parsed::Value(value) => value,
    };

    Ok(limit.clamp(1, i64::from(max_limit)) as u32)
}

/// v1 `Endpoint::_handle_all` (`api/endpoint.py:313-322`): `page` and `limit`
/// are parsed, then `page = max(1, page)` and
/// `limit = min(max(1, limit), max_limit)`, where `max_limit` is the class
/// attribute defaulting to 100 (`api/endpoint.py:84`). A malformed value of
/// either kind is `400 "Invalid pagination"` — v1 parses `page` first, so an
/// equally-bad pair reports the same text either way.
///
/// v1 hands any page straight to SQL and lets it answer an empty window, so the
/// page is saturated rather than rejected and the offset is saturating: an absurd
/// page cannot wrap into a real one. Returns `(per_page, page, offset)`.
pub fn pagination(
    limit: Option<&str>,
    page: Option<&str>,
    default_limit: i64,
    max_limit: u32,
    message: &str,
) -> laravel::Result<(u32, u32, u32)> {
    let per_page = limit_only(limit, default_limit, max_limit, message)?;

    let page = match v1_int(page) {
        Parsed::Absent => 1,
        Parsed::Bad => laravel::abort!(400, message),
        Parsed::Value(value) => value,
    };

    let page = u32::try_from(page.max(1)).unwrap_or(u32::MAX);
    let offset = u64::from(page - 1)
        .saturating_mul(u64::from(per_page))
        .try_into()
        .unwrap_or(u32::MAX);

    Ok((per_page, page, offset))
}

/// v1 `system.py:269-275`: `offset` defaults to `0`; a malformed value AND a
/// negative one are both the same 400 in the same words.
pub fn offset_only(raw: Option<&str>, message: &str) -> laravel::Result<i64> {
    match v1_int(raw) {
        Parsed::Absent => Ok(0),
        Parsed::Bad => laravel::abort!(400, message),
        Parsed::Value(value) if value < 0 => laravel::abort!(400, message),
        Parsed::Value(value) => Ok(value),
    }
}

/// v1 tip `api/thread_page.py:12-18` `_positive`, the parser both of a thread
/// read's paging arguments go through. Unlike the two helpers above it is NOT a
/// `int()` parse with a default: the argument is either absent — v1's `None`,
/// which means "no bound", so for `limit` the WHOLE thread — or it must be all
/// digits and at least 1. The 400 is worded after the argument's own name:
/// `"<name> must be a positive integer"`.
///
/// `str.isdigit()` is the Unicode digit property, so [`char::is_numeric`] is the
/// same test. Two divergences, stated rather than hidden:
///   * Python's `int()` is unbounded and the value goes straight into SQL, while
///     a driver-bound parameter is an `i64`: an all-digit argument wider than
///     `i64` is a 400 here and an (necessarily empty) window in v1.
///   * A digit `int()` cannot read at all — `'²'` passes `isdigit()` and raises
///     `ValueError` — is a 500 in v1 and a 400 here.
pub fn positive(name: &str, raw: Option<&str>) -> laravel::Result<Option<i64>> {
    let Some(text) = raw else {
        return Ok(None);
    };

    // `abort!` EXPANDS TO A `return`, so it cannot be tucked behind a closure:
    // the `return` would leave the closure instead of the handler.
    if text.is_empty() || !text.chars().all(char::is_numeric) {
        laravel::abort!(400, format!("{name} must be a positive integer"));
    }

    match text.parse::<i64>() {
        Ok(value) if value >= 1 => Ok(Some(value)),
        _ => laravel::abort!(400, format!("{name} must be a positive integer")),
    }
}
