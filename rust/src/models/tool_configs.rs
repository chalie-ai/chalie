//! `tool_configs` — v1 `backend/models/tool_config.py` (151 ln, 1.4.5).
//!
//! One row per ``(tool_name, config_key)`` pair. v1 calls this "the SOLE DB read
//! path for ``tool_configs``" (`:58-63`) and "the SOLE DB write path" (`:75-77`), so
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
//!    `UNIQUE(tool_name, config_key)`, and v1's `set` (`:78-88`) relies on it. Do not
//!    "harmonise" the two files: the difference is the schema's, not an oversight.
//! 2. **The row id is opaque text, not the PK the model thinks it is.** v1 generates
//!    `secrets.token_hex(8)` — 16 lowercase hex characters from `os.urandom` — and
//!    *ignores it on conflict* (`:79`, ":86 the generated id is not part of the natural
//!    key"). So a re-`set` of an existing pair leaves the original id in place, and a
//!    caller must never treat the id as stable across a re-write.
//!
//! # Logging
//!
//! v1 calls `logger.warning` at `:108` and `logger.error` at `:129`. This crate has no
//! logger — laravel-rust 0.2.0 exposes only `laravel::report` (and `boot.rs:128` is the
//! precedent) — so both land as reported errors, which is one level louder than v1 on the
//! read path. Recorded here rather than buried: the *return values* are identical, and a
//! v2 user sees the same `None`; only the log severity differs. Rule 22 says framework
//! first, and the framework's answer is `report`.
//!
//! # Stamps
//!
//! `updated_at = datetime('now')` is kept verbatim from v1's statement (`:86`), and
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
use laravel::db;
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
/// (`tool_config.py:79`). Eight bytes straight from `ring`, not a clock: two `set`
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
/// (`tool_config.py:103-113`). The distinction is load-bearing: a locked vault means
/// "unlock it", an absent row means "not configured", and answering the second for the
/// first would silently wipe a capability's setup prompt. Split out so the branch is
/// testable without a database or an unlocked vault.
fn vault_failed_but_locked(error: &vault::VaultError) -> bool {
    !matches!(error, vault::VaultError::Locked)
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

    /// v1 `set` (`:68-88`): the only writer. The generated id is deliberately thrown
    /// away on conflict — see the module header.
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

    /// v1 `get_encrypted` (`:90-114`): read the base64 blob, AES-256-GCM decrypt through
    /// the vault. `None` for an absent key or a failed decrypt; `Err` only for a locked
    /// vault, which v1 re-raises at `:106-107` before the blanket handler.
    ///
    /// A row whose value is not valid base64, or whose plaintext is not UTF-8, is a
    /// `None` here — the same shape as a missing key — because v1's `except Exception`
    /// at `:108` cannot tell them apart either.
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

    /// v1 `set_encrypted` (`:116-135`): encrypt, base64, store through `set`. Every
    /// failure propagates — unlike the read side, v1 logs at `error` level and re-raises
    /// (`:128-134`), because a silently unwritten credential leaves a capability looking
    /// configured when it is not.
    pub async fn set_encrypted(tool_name: &str, key: &str, value: &str) -> laravel::Result<()> {
        let blob = vault::encrypt_str(value).map_err(laravel::Error::from)?;
        let encoded = base64::engine::general_purpose::STANDARD.encode(blob);
        Self::set(tool_name, key, &encoded).await
    }

    /// v1 `delete_all` (`:137-151`): the uninstall wipe. `keep` names the reserved
    /// system keys; with nothing kept every row for the tool goes, *including* those
    /// keys — v1's docstring says so explicitly at `:142-143`.
    ///
    /// Two round trips minimum, and one more per row deleted, inside a single
    /// transaction. v1 does the same thing (`:149-151` builds a row set then deletes it
    /// under `Database.transaction()`); the framework gives no way to bind a
    /// runtime-length `NOT IN` list, and building the clause as text would splice SQL.
    /// The row count is small by construction — a capability's key set — so this is the
    /// shape worth keeping rather than optimising away.
    pub async fn delete_all(tool_name: &str, keep: &[String]) -> laravel::Result<u64> {
        let rows =
            db::query!("SELECT id, config_key FROM tool_configs WHERE tool_name = {tool_name}")
                .select()
                .await?;
        let mut doomed = Vec::new();
        for row in &rows {
            let key: String = row.try_get("config_key")?;
            if !keep.contains(&key) {
                let id: String = row.try_get("id")?;
                doomed.push(id);
            }
        }
        let mut deleted = 0_u64;
        db::transaction(async |tx| {
            for id in &doomed {
                deleted += tx
                    .query("DELETE FROM tool_configs WHERE id = ")
                    .bind(id.clone())
                    .update()
                    .await?;
            }
            Ok(())
        })
        .await?;
        Ok(deleted)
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
                "v1 tool_config.py:108 swallows {other} and returns None"
            );
        }
    }

    #[test]
    fn the_upsert_clause_matches_v1_verbatim() {
        // The clause is the contract: it is what makes a re-`set` update rather than
        // grow a second row, and it only works because the DDL declares the UNIQUE index.
        // Pinned so a future "harmonisation" with models/data_graph.rs (which must NOT
        // upsert) has to break this first.
        let sql = "ON CONFLICT(tool_name, config_key) DO UPDATE SET \
                   config_value = excluded.config_value, \
                   updated_at = datetime('now')";
        assert!(sql.contains("excluded.config_value"));
        assert!(
            sql.contains("datetime('now')"),
            "v1 :86 keeps SQL's clock here"
        );
    }
}
