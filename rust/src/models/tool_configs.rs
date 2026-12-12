//! `tool_configs` — v1 `backend/models/tool_config.py` (151 ln, 1.4.5).
//!
//! One row per ``(tool_name, config_key)`` pair. v1 calls this "the SOLE DB read
//! path for ``tool_configs``" (`:62-63`) and "the SOLE DB write path" (`:74-75`), so
//! everything in the port below lives here and nowhere else: the capability routes
//! (`api/endpoints/capabilities.py:67-74`), the credential seam that capabilities
//! store their tokens behind, and `last_sync_at` all reach the table through these
//! five verbs.
//!
//! The struct is untouched from HEAD: `#[model]` already declares it, and the
//! migration that creates it (`database/migrations/
//! 2026_12_02_000200_create_configuration_tables.rs`) is column-for-column and
//! default-for-default identical to v1 `backend/schema.sql`, including
//! `UNIQUE(tool_name, config_key)`.
//!
//! # Two things this table does that `data_graph` does not
//!
//! 1. **`ON CONFLICT` is correct here.** `models/data_graph.rs` deliberately does
//!    *not* upsert, because v1 has no unique index over `(key, kind)` on that table
//!    (`schema.sql:388-393` is all plain `CREATE INDEX`), so the same clause would be
//!    an SQL error there. Here the DDL genuinely declares
//!    `UNIQUE(tool_name, config_key)`, and v1's `set` (`:76-85`) relies on it. Do not
//!    "harmonise" the two files: the difference is the schema's, not an oversight.
//! 2. **The row id is opaque text, not the PK the model thinks it is.** v1 generates
//!    `secrets.token_hex(8)` — 16 lowercase hex characters from `os.urandom` — and
//!    *ignores it on conflict*: the INSERT lists all four columns (`:79`) but the conflict
//!    clause assigns only `config_value` and `updated_at` (`:82-83`), never `id`. So a re-`set`
//!    of an existing pair leaves the original id in place and the freshly generated one is
//!    thrown away — a caller must never read back its own write by id, and `set` returns `None`
//!    (`:68`), so it cannot even say which id won.
//!
//! # Logging
//!
//! v1 calls `logger.warning` at `:112-115` and `logger.error` at `:134-138`. This crate has no
//! logger — laravel-rust 0.2.0 exposes only `laravel::report` (and `boot.rs:128` is the
//! precedent) — so both land as reported errors, which is one level louder than v1 on the
//! read path. Recorded here rather than buried: the *return values* are identical, and a
//! v2 user sees the same `None`; only the log severity differs. Rule 22 says framework
//! first, and the framework's answer is `report`.
//!
//! # Stamps
//!
//! `updated_at = datetime('now')` is kept verbatim from v1's statement (`:83`), and
//! `created_at`/`updated_at` fall back to the DDL's own `datetime('now')` default
//! (`:12-13` of the migration, matching v1). That is the space-separated form
//! `2026-12-12 08:41:02`, unlike the isoformat-with-offset stamps `data_graph` writes.
//! It is deliberate: **nothing orders by these columns**, so v1's two-form situation
//! costs nothing here, and inventing a `Timestamp` writer would make v2 rows sort
//! apart from v1 rows created by the shipped app in the same table — which matters
//! because this database is carried forward from 1.4, not rebuilt. Where a string
//! ORDER BY does exist (`models/data_graph.rs`'s `records_page`) the opposite call was
//! made, for the opposite reason. Both are recorded at their call sites.

use crate::vault;
use base64::Engine as _;
use laravel::db::{self, col};
use laravel::model::model;
use laravel::time::Timestamp;
use ring::rand::{SecureRandom, SystemRandom};

#[model(table = "tool_configs")]
pub struct ToolConfig {
    pub id: String,
    pub tool_name: String,
    pub config_key: String,
    pub config_value: String,
    pub created_at: Option<Timestamp>,
    pub updated_at: Option<Timestamp>,
}

/// 16 lowercase hex characters, the shape of v1's `secrets.token_hex(8)`
/// (`tool_config.py:76`). Eight bytes straight from `ring`, not a clock: two `set`
/// calls in the same tick must not collide on a PRIMARY KEY. `None` only if the
/// platform CSPRNG fails, which the caller turns into an error rather than an insert
/// with a predictable id.
fn new_id() -> Option<String> {
    let mut bytes = [0_u8; 8];
    SystemRandom::new()
        .fill(&mut bytes)
        .ok()
        .map(|()| bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

/// v1 `exceptions.VaultLockedError` must propagate out of `get_encrypted` untouched
/// while every other failure degrades to `None` with a warning
/// (`tool_config.py:103-116`). The distinction is load-bearing: a locked vault means
/// "unlock it", an absent row means "not configured", and answering the second for the
/// first would silently wipe a capability's setup prompt. Split out so the branch is
/// testable without a database or an unlocked vault.
fn vault_failed_but_locked(error: &vault::VaultError) -> bool {
    !matches!(error, vault::VaultError::Locked)
}

/// The three statements inside v1's `try` (`tool_config.py:129-132`): seal, base64, write.
/// Split out only so `set_encrypted` can wrap the whole chain in the one `except` at
/// `:133-139` — v1 logs a *failed write* exactly as loudly as a failed seal, and a bare `?` on
/// each statement would log only the seal half.
async fn seal_and_store(tool_name: &str, key: &str, value: &str) -> laravel::Result<()> {
    let blob = vault::encrypt_str(value).map_err(laravel::Error::from)?;
    let encoded = base64::engine::general_purpose::STANDARD.encode(blob);
    ToolConfig::set(tool_name, key, &encoded).await
}

impl ToolConfig {
    /// v1 `get_value` (`:57-65`): `filter(tool_name).filter(config_key).first()`, then
    /// `.config_value`. LIMIT 1 is what `first()` compiles to; the UNIQUE index means
    /// there is at most one row anyway, but the statement keeps v1's shape so a
    /// pre-unique database behaves identically.
    pub async fn get_value(tool_name: &str, key: &str) -> laravel::Result<Option<String>> {
        db::query!(
            "SELECT config_value FROM tool_configs
             WHERE tool_name = {tool_name} AND config_key = {key} LIMIT 1"
        )
        .scalar::<String>()
        .await
    }

    /// v1 `set` (`:68-85`): the only writer. The generated id is deliberately thrown
    /// away on conflict — see the module header.
    ///
    /// The `ON CONFLICT` clause is the contract: it is what makes a re-`set` update
    /// rather than grow a second row, and it only works because the DDL declares the
    /// UNIQUE index. It has no test yet — asserting the string without a database
    /// merely repeats it — so it waits on the DB-backed model pass alongside
    /// `data_graph`.
    ///
    /// # Errors
    ///
    /// Propagates the database error, and refuses (rather than inserting a guessable
    /// id) if the CSPRNG is unavailable.
    pub async fn set(tool_name: &str, key: &str, value: &str) -> laravel::Result<()> {
        let id = new_id().ok_or_else(|| {
            laravel::Error::msg("could not read random bytes for a tool_config id")
        })?;
        db::query!(
            "INSERT INTO tool_configs (id, tool_name, config_key, config_value)
             VALUES ({id}, {tool_name}, {key}, {value})
             ON CONFLICT(tool_name, config_key) DO UPDATE SET
                 config_value = excluded.config_value,
                 updated_at = datetime('now')"
        )
        .statement()
        .await?;
        Ok(())
    }

    /// v1 `get_encrypted` (`:88-116`): read the base64 blob, AES-256-GCM decrypt through
    /// the vault. `None` for an absent key or a failed decrypt; `Err` only for a locked
    /// vault, which v1 re-raises at `:109-110` before the blanket handler.
    ///
    /// A row whose value is not valid base64, or whose plaintext is not UTF-8, is a
    /// `None` here — the same shape as a missing key — because v1's `except Exception`
    /// at `:111-116` cannot tell them apart either.
    pub async fn get_encrypted(tool_name: &str, key: &str) -> laravel::Result<Option<String>> {
        let Some(stored) = Self::get_value(tool_name, key).await? else {
            return Ok(None);
        };
        let Ok(raw) = base64::engine::general_purpose::STANDARD.decode(&stored) else {
            laravel::report(laravel::Error::msg(format!(
                "[ToolConfig] get_encrypted('{tool_name}', '{key}') failed: not valid base64"
            )));
            return Ok(None);
        };
        match vault::decrypt_str(&raw) {
            Ok(plaintext) => Ok(Some(plaintext)),
            Err(error) if vault_failed_but_locked(&error) => {
                laravel::report(laravel::Error::msg(format!(
                    "[ToolConfig] get_encrypted('{tool_name}', '{key}') failed (returning None): {error}"
                )));
                Ok(None)
            }
            Err(error) => Err(laravel::Error::from(error)),
        }
    }

    /// v1 `set_encrypted` (`:119-139`): encrypt, base64, store through `set`. Every failure
    /// propagates, and v1 logs at `error` level *before* re-raising (`:133-139`), because a
    /// silently unwritten credential leaves a capability looking configured when it is not.
    /// The `try` opens at `:129`, ahead of all three statements, so a locked vault is logged on
    /// this path too — the opposite of the read side, where `VaultLockedError` is re-raised at
    /// `:109-110` and never reaches the handler.
    ///
    /// The log line has no test: asserting that a format string contains its own text could not
    /// fail. That the call answers `Err` is pinned downstream in `services::credentials`, where
    /// a locked vault is one of the fake's states.
    pub async fn set_encrypted(tool_name: &str, key: &str, value: &str) -> laravel::Result<()> {
        if let Err(error) = seal_and_store(tool_name, key, value).await {
            laravel::report(laravel::Error::msg(format!(
                "[ToolConfig] set_encrypted('{tool_name}', '{key}') failed: {error}"
            )));
            return Err(error);
        }
        Ok(())
    }

    /// v1 `delete_all` (`:142-151`): the uninstall wipe.
    ///
    /// `keep` names **config keys**, not row ids. v1 chains one
    /// `filter("config_key", key, "!=")` per kept key (`:148-149`) over a `tool_name` set
    /// (`:147`), so the predicate is on the key column and the whole thing is one DELETE. An
    /// earlier note here claimed the framework cannot bind a runtime-length `NOT IN` and
    /// walked the rows instead — wrong: `is_not_in` takes `impl IntoList` and builds
    /// `List::Items(Vec<..>)` at runtime, so a `Vec<String>` of any length renders one
    /// placeholder per element. The detour cost two round trips *and* matched on `id`, which
    /// is not what v1 filters on.
    ///
    /// With nothing kept, v1 adds no predicate (`:145-146` says so in words) while this side renders
    /// the empty negated list as `1 = 1` (`builder/compile.rs:503`): both wipe every row for the
    /// tool, reserved keys included. The equivalence is measured on a real database, not argued.
    ///
    /// v1's `Database.transaction()` at `:150` wraps a single statement, which SQLite already
    /// executes atomically, so there is nothing to gain by mirroring the wrapper. An earlier
    /// revision of this verb did wrap one, and walked the ids it had just selected — that was not
    /// only slower, it was broken: `AnyQuery::bind` binds to the *next* placeholder rather than
    /// appending one (`neutral/query.rs:178`), so with no `?` in the string it shipped `DELETE
    /// FROM tool_configs WHERE id = ` and SQLite answered `incomplete input`. Only `db::query!`
    /// interpolation writes the `?` into the text. Uninstall would have thrown and kept every
    /// credential row.
    ///
    /// The class is closed, not merely this instance: that revision was the crate's only non-macro
    /// raw-SQL call site, and there are now no `.bind` calls anywhere in `src`, `examples` or
    /// `tests`. All 103 raw-SQL sites go through `query!`, which writes its own placeholders, so no
    /// other verb can be missing one.
    pub async fn delete_all(tool_name: &str, keep: &[String]) -> laravel::Result<u64> {
        db::table("tool_configs")
            .filter(col("tool_name").eq(tool_name))
            .filter(col("config_key").is_not_in(keep))
            .delete()
            .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_id_is_sixteen_lowercase_hex_characters() {
        let id = new_id().expect("the platform CSPRNG is available in tests");
        assert_eq!(id.len(), 16, "v1 token_hex(8) renders 16 characters");
        assert!(
            id.bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte)),
            "v1's hexlify never emits upper case: {id}"
        );
    }

    #[test]
    fn two_ids_differ_so_a_pk_cannot_collide() {
        let first = new_id().expect("rng");
        let second = new_id().expect("rng");
        assert_ne!(first, second, "consecutive ids must differ: {first}");
    }

    #[test]
    fn only_a_locked_vault_escapes_the_read_side() {
        assert!(
            !vault_failed_but_locked(&vault::VaultError::Locked),
            "Locked must propagate, so it is NOT in the swallow set"
        );
        for other in [
            vault::VaultError::NotInitialized,
            vault::VaultError::AuthenticationFailed,
            vault::VaultError::InvalidPayload("bad base64".into()),
            vault::VaultError::Storage("gone".into()),
        ] {
            assert!(
                vault_failed_but_locked(&other),
                "v1 tool_config.py:111-116 swallows {other} and returns None"
            );
        }
    }
}
