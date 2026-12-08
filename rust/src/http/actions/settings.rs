use crate::dto::query::listing::Listing;
use crate::dto::request::settings::{AutoArchiveChange, PersonalityRequest};
use crate::dto::response::settings::{AutoArchiveResponse, PersonalityResponse};
use crate::http::rest;
use laravel::prelude::*;

const PERSONALITY: &str = "personality";
const NEUTRAL: [i64; 5] = [0, 0, 0, 0, 0];
const FALLBACK_VOICE: &str = "Engage naturally as a peer.";

/// v1 `models/setting.py:54` — the one settings key the auto-archive sweep reads.
/// Off is the absence of the row, which is why there is no `0`/`false` value.
const AUTO_ARCHIVE_DAYS: &str = "auto_archive_days";
/// v1 tip `api/request/settings.py:39`: `Literal[1, 3, 5, 7, 14, 30, 90]`.
const WINDOWS: [i64; 7] = [1, 3, 5, 7, 14, 30, 90];

fn axes(raw: Option<String>) -> Vec<i64> {
    let parsed = raw
        .as_deref()
        .and_then(|value| serde_json::from_str::<Vec<i64>>(value).ok());

    match parsed {
        Some(axes) if axes.len() == 5 => axes,
        _ => NEUTRAL.to_vec(),
    }
}

pub async fn personality_get(
    Params(_id): Params<Option<String>>,
    Query(_listing): Query<Listing>,
) -> laravel::Result<Json<PersonalityResponse>> {
    Ok(Json(PersonalityResponse {
        tuple_: axes(rest::setting_get(PERSONALITY).await?),
        voice: FALLBACK_VOICE.to_string(),
    }))
}

pub async fn personality_post(
    Params(_id): Params<Option<String>>,
    Valid(body): Valid<PersonalityRequest>,
) -> laravel::Result<Json<PersonalityResponse>> {
    if body.tuple_.len() != 5 || body.tuple_.iter().any(|axis| !(-2..=2).contains(axis)) {
        laravel::abort!(422, "Invalid personality tuple");
    }

    let stored = serde_json::json!(&body.tuple_).to_string();

    rest::setting_put(PERSONALITY, &stored).await?;

    Ok(Json(PersonalityResponse {
        tuple_: body.tuple_,
        voice: FALLBACK_VOICE.to_string(),
    }))
}

/// `GET /api/settings/auto-archive` — the idle window in days, or null when the
/// sweep is off. v1 tip `AutoArchiveAction.get`
/// (`api/actions/settings/auto_archive.py:41-43`): it ignores `id` because the
/// setting is instance-wide, so neither verb can 404.
pub async fn auto_archive_get(
    Params(_id): Params<Option<String>>,
    Query(_listing): Query<Listing>,
) -> laravel::Result<Json<AutoArchiveResponse>> {
    let days = rest::setting_get(AUTO_ARCHIVE_DAYS)
        .await?
        .and_then(|raw| raw.trim().parse::<i64>().ok());

    Ok(Json(AutoArchiveResponse { days }))
}

/// v1 tip `thread_archive_service.py:47` — the description stored on the row.
const AUTO_ARCHIVE_NOTE: &str =
    "Days a thread stays idle before Chalie archives it; no row = never";

/// `POST /api/settings/auto-archive` — pick a window, or null to switch the
/// sweep off by deleting the row. v1 tip `AutoArchiveAction.post` (`:45-49`) answers
/// with what it was given, not with what it read back, and clearing means removing
/// the row rather than storing a falsy value (`thread_archive_service.py:58-64`). A
/// window outside the `Literal` set never reaches the sweep: v1 refuses it at the
/// boundary (`AutoArchiveChange`, `api/request/settings.py:39`) with the uniform
/// `"Validation failed"` body (`api/dto/boundary.py:44`), so that is the text here
/// too — v2 carries no per-field `details` array, which is a wire difference rather
/// than a parity claim. The sweep itself is `cron/jobs/auto_archive.py`, unported
/// (pass 5).
pub async fn auto_archive_post(
    Params(_id): Params<Option<String>>,
    Valid(body): Valid<AutoArchiveChange>,
) -> laravel::Result<Json<AutoArchiveResponse>> {
    match body.days {
        Some(days) if WINDOWS.contains(&days) => {
            rest::setting_set(
                AUTO_ARCHIVE_DAYS,
                &days.to_string(),
                "int",
                AUTO_ARCHIVE_NOTE,
            )
            .await?;
        }
        Some(_) => laravel::abort!(422, "Validation failed"),
        None => rest::setting_delete(AUTO_ARCHIVE_DAYS).await?,
    }

    Ok(Json(AutoArchiveResponse { days: body.days }))
}
