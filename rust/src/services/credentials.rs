//! The production [`CredentialStore`]: v1's `models.tool_config.ToolConfig` +
//! `services.vault_service`, in one place.
//!
//! v1 has no credential layer of its own — a capability asks
//! [`crate::agent::capability::AbstractCapability`] to store a secret and that
//! calls `ToolConfig.set_encrypted(self.get_id(), key, value)`
//! (`/Users/dylangrech/.chalie/app/backend/capabilities/base.py:137`). So this
//! file *is* the model, and everything it promises is measured against the
//! shipped 1.4.5 source at the absolute paths cited below, not against the
//! docstring on the trait.
//!
//! # The envelope, from v1's code
//!
//! `set_encrypted` takes **plaintext** — the method name describes the stored
//! row, not the argument. `/Users/dylangrech/.chalie/app/backend/models/tool_config.py:130-132`
//! encrypts, base64s, and writes, in that order:
//!
//! ```python
//! blob = get_vault_service().encrypt_str(value)      # tool_config.py:130
//! encrypted = base64.b64encode(blob).decode()        # tool_config.py:131
//! cls.set(tool_name, key, encrypted)                 # tool_config.py:132
//! ```
//!
//! and `encrypt_str` returns `nonce || ciphertext || tag` — 12 random bytes
//! (`/Users/dylangrech/.chalie/app/backend/services/vault_service.py:359`,
//! `_NONCE_SIZE = 12` at `vault_service.py:27`) followed by the AES-256-GCM
//! output with its 16-byte tag appended (`vault_service.py:360`, concatenated at
//! `vault_service.py:361`; the wire format is stated at `vault_service.py:352`).
//!
//! So `config_value` holds **standard-alphabet, padded base64 of
//! `nonce(12) || ciphertext || tag(16)`, with no prefix and no separator**. There
//! is no `gcm:` marker anywhere in v1. Length rule: `4/3 * (28 + len(plaintext))`,
//! rounded up to a multiple of 4 — pinned by
//! [`tests::the_stored_value_is_base64_of_nonce_ciphertext_then_tag`], which was
//! cross-checked against `/Users/dylangrech/.chalie/venv/bin/python` (3.11.14,
//! cryptography 50.0.2): a 12-byte plaintext yields 56 base64 characters and an
//! empty one 40, both of which [`tests`] reproduce through the same envelope.
//!
//! # The three orderings that are easy to get wrong
//!
//! 1. **Encrypt before you write.** v1 seals at `tool_config.py:130` and only
//!    then reaches the database at `tool_config.py:132`, so a sealed vault costs
//!    zero statements. Writing first would put a plaintext row on disk.
//! 2. **Read before you consult the vault.** `get_encrypted` calls `get_value`
//!    at `tool_config.py:103` and returns `None` for a missing row at
//!    `tool_config.py:104-105` — *before* any crypto — so an absent credential
//!    reads as absent even while the vault is locked. The base64 decode at
//!    `tool_config.py:107` also precedes the decrypt at `tool_config.py:108`, so
//!    a row that is not base64 reads as absent on a locked vault too.
//! 3. **Only `Locked` escapes `get_encrypted`.** Everything else inside the
//!    `try` at `tool_config.py:106-108` is caught at `tool_config.py:111-116`,
//!    logged as a warning, and answered with `None`: a rotated DEK, a tampered
//!    blob, a failed tag check, non-UTF-8 plaintext. `VaultLockedError` is
//!    re-raised instead (`tool_config.py:109-110`) because "no credential" and
//!    "unlock the vault" are different sentences for a user. A database failure
//!    is *not* inside that `try` — `get_value` is at `tool_config.py:103` — so it
//!    propagates out of the model and is swallowed one level up by
//!    `load_credential` (`base.py:175-179`), which is where the warning belongs.
//!
//! # Why the locked check lives here
//!
//! [`crate::vault::decrypt`] splits the blob *before* it looks for a cached DEK,
//! so a short blob on a sealed vault answers `InvalidPayload` where v1's
//! `decrypt` checks `is_unlocked()` first
//! (`/Users/dylangrech/.chalie/app/backend/services/vault_service.py:372-373`,
//! before the slice at `vault_service.py:374-375`). The [`Envelope`] seam exposes
//! [`Envelope::unlocked`] (v1's `is_unlocked`, `vault_service.py:301`) so this
//! module can hold v1's ordering without touching `vault.rs`, which this lane
//! does not own.
//!
//! # Statements, and who owns them
//!
//! **This file issues no SQL.** v1 is explicit that the model owns it:
//! `/Users/dylangrech/.chalie/app/backend/models/tool_config.py:62-63` calls
//! `get_value` "the SOLE DB read path for ``tool_configs``" and `:74-75` calls `set`
//! "the SOLE DB write path", and `src/models/tool_configs.rs` is that owner in this
//! crate. So [`SqlRows`] is an adapter, one bridged hop per method into one verb of
//! [`crate::models::ToolConfig`], and every SQL-shaped decision lives there: the
//! column list, the conflict target, the `datetime('now')` stamps, the id alphabet.
//! What this file owns is the *credential* semantics, which the model's verbs cannot
//! express as data: the envelope, the base64 shape, and which failure is `None` and
//! which is `Err`.
//!
//! The cost of one call, which is what a boot container has to be sized against:
//!
//! | method | statements issued by the model | bridged hops | holds a connection? |
//! |---|---|---|---|
//! | `get_encrypted` | 1 (`SELECT config_value … LIMIT 1`, `tool_configs.rs:111-112`) | 1 | no |
//! | `set_encrypted` | 1 (`INSERT … ON CONFLICT … DO UPDATE`, `tool_configs.rs:136-140`) | 1 (the seal costs no hop) | no |
//! | `delete_all` | 1 (`DELETE … WHERE tool_name = ? AND config_key NOT IN (…)`, `tool_configs.rs:211-217`) | 1 | no |
//! | a locked `set_encrypted` | 0 | 0 | no |
//!
//! No method holds a connection. All three are single statements, so each hop carries
//! one and SQLite's own atomicity is enough — which is also what v1 does: its
//! `delete_all` chains one `config_key != ?` per kept key (`tool_config.py:148-149`)
//! over the tool's row set (`:147`) and issues one `DELETE` (`:151`), inside a
//! `Database.transaction()` (`:150`) that wraps that single statement and buys nothing.
//! An earlier draft of this table described the model's delete as a `SELECT` plus one
//! `DELETE` per doomed row; that was the shape at the lane's base commit, and
//! `f036166f` replaced it.
//!
//! The reason a single upsert is expressible at all is the schema:
//! `database/migrations/2026_12_02_000200_create_configuration_tables.rs:14`
//! declares `UNIQUE(tool_name, config_key)` inside the `CREATE TABLE`, which is the
//! exact conflict target v1 names at `tool_config.py:81`, and the same file's `:8`
//! gives `id TEXT PRIMARY KEY` — hence `ToolConfig.id` being a `String` while every
//! other model in the crate has an integer id. v1 generates a fresh
//! `secrets.token_hex(8)` on every call (`tool_config.py:76`) and lets the conflict
//! arm discard it (`tool_config.py:71-72`), which is why the model mints one
//! unconditionally.
//!
//! `created_at`/`updated_at` are absent from the insert list, which is v1's own
//! choice (`tool_config.py:79` names four columns, not six): the table defaults them
//! to `datetime('now')`
//! (`database/migrations/2026_12_02_000200_create_configuration_tables.rs:12-13`).
//! The conflict arm refreshes only `updated_at`, again with `datetime('now')`
//! (`tool_config.py:83`), so the row's creation stamp survives a re-key.
//!
//! # The bridge
//!
//! `CredentialStore` is a sync, dyn-compatible trait held as
//! `Arc<dyn CredentialStore>`, while every query in this crate is `async fn`.
//! [`bridge::call`] is the crate's only sanctioned jump, and this is its first
//! database consumer: the caller's `laravel::context::Context` is captured on the
//! calling thread inside `bridge::call` and re-entered on the worker, so the DB
//! defaults travel with the future. [`tests::the_store_answers_from_inside_a_running_runtime`]
//! is the database equivalent of the regression `bridge.rs` keeps for HTTP.
//!
//! The split that matters here: the *statements* are `crate::models`'s, the *hops*
//! are this file's. A sync trait object cannot `await`, so every call into the
//! model's `async fn` verbs is wrapped in one `bridge::call`, and the model stays
//! callable from async code without a second copy of itself.

use std::sync::Arc;
use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;

use crate::agent::capability::CredentialStore;
use crate::models::ToolConfig;
use crate::services::bridge;
use crate::vault::{self, VaultError};

/// Wall clock allowed for one bridged hop. The floor is not arbitrary: sqlite is
/// configured with `busy_timeout=5000`
/// (`src/config/database.rs:23`), so a write that meets a lock legitimately
/// waits five seconds before it fails. A budget under that would report
/// [`bridge::BridgeError::TimedOut`] where the database was about to answer,
/// which is the failure mode `bridge::call` warns about in its own doc comment.
/// The remainder covers handing the task to a worker and an unrelated migration
/// holding the write lock.
///
/// It is a per-hop budget, and one hop is one statement: all three model verbs are
/// single statements (`src/models/tool_configs.rs:111-112`, `:136-140`, `:211-217`), so
/// the budget never has to cover a batch. The `NOT IN` list grows with a capability's
/// key set, which is small by construction, so 30 seconds bounds a hop generously.
const DB_BUDGET: Duration = Duration::from_secs(30);

/// The crypto half of v1, as a seam: `services.vault_service.VaultService`
/// restricted to the three calls `ToolConfig` actually makes
/// (`encrypt_str` at `tool_config.py:130`, `decrypt_str` at `tool_config.py:108`,
/// `is_unlocked` at `vault_service.py:301` through the guards at
/// `vault_service.py:357,372`).
///
/// Sealing it is not a second envelope: the production implementation below is
/// three delegations to [`crate::vault`], whose AES-256-GCM path was proven
/// 193/193 against v1's own vectors.
///
/// The seam exists for the tests. [`crate::vault::unlock`] (`src/vault.rs:523`)
/// is public, so production can install a DEK — but it reads it out of
/// `vault_config`, which means a unit test would need a migrated database and an
/// initialized vault before it could observe anything, and it costs a
/// `KDF_ITERATIONS`-round PBKDF2 (`src/vault.rs:26`, 600_000) per unlock. A test
/// that could only ever see the locked half of this module would prove nothing
/// about the unlocked half, so the test implementation drives the *same*
/// [`vault::seal`], [`vault::join`], [`vault::split`] and [`vault::open`] calls
/// `vault::encrypt` and `vault::decrypt` make internally
/// (`src/vault.rs:836-841`, `src/vault.rs:865-879`) with a key it owns. The wire
/// format stays the crate's; only the key source differs, which is the one part
/// of v1's vault that has no parity surface in `config_value`.
trait Envelope: Send + Sync {
    /// v1 `vault_service.py:301-303`.
    fn unlocked(&self) -> bool;

    /// v1 `vault_service.py:381-383` → `nonce || ciphertext || tag`
    /// (`vault_service.py:361`).
    fn seal(&self, value: &str) -> Result<Vec<u8>, VaultError>;

    /// v1 `vault_service.py:385-387`.
    fn open(&self, blob: &[u8]) -> Result<String, VaultError>;
}

/// The real vault.
struct VaultEnvelope;

impl Envelope for VaultEnvelope {
    fn unlocked(&self) -> bool {
        vault::unlocked()
    }

    fn seal(&self, value: &str) -> Result<Vec<u8>, VaultError> {
        vault::encrypt_str(value)
    }

    fn open(&self, blob: &[u8]) -> Result<String, VaultError> {
        vault::decrypt_str(blob)
    }
}

/// The database half of v1's `ToolConfig`, as a seam: the three reads and writes
/// `tool_config.py` issues. The production implementation ([`SqlRows`]) delegates
/// every one of them to [`crate::models::ToolConfig`] and so owns no SQL; this
/// signature is the *credential* view of the table, and it is what the tests drive.
///
/// Kept separate from [`Envelope`] because the two fail differently — a vault
/// refusal is data this module must classify (`Locked` is re-raised at
/// `tool_config.py:109-110` while a bad blob is answered with `None` at
/// `tool_config.py:111-116`), whereas a database failure is reported by the
/// caller (`base.py:175-179`).
///
/// Kept separate from [`Envelope`] because the two fail differently — a vault
/// refusal is data this module must classify (`Locked` is re-raised at
/// `tool_config.py:109-110` while a bad blob is answered with `None` at
/// `tool_config.py:111-116`), whereas a database failure is reported by the
/// caller (`base.py:175-179`).
trait ToolConfigRows: Send + Sync {
    /// v1 `tool_config.py:57-65` — the sole read path, and the only query that
    /// can answer `None` because of where the row is, rather than what is in it.
    fn value_of(&self, tool_name: &str, key: &str) -> Result<Option<String>, VaultError>;

    /// v1 `tool_config.py:68-85` — the model's single upsert against the
    /// `(tool_name, config_key)` pair. Takes the already-encoded value, so the
    /// caller decides the envelope and this seam cannot store a plaintext secret.
    fn store(&self, tool_name: &str, key: &str, value: &str) -> Result<(), VaultError>;

    /// v1 `tool_config.py:141-151` — every row for the tool except the kept
    /// keys; with nothing kept, every row for the tool.
    fn drop_except(&self, tool_name: &str, keep: &[String]) -> Result<(), VaultError>;
}

/// Turns a statement's failure into the one `VaultError` variant that means
/// "the store, not the crypto". v1 has no such distinction — a SQLAlchemy error
/// simply escapes `get_encrypted` (`tool_config.py:103` sits outside the `try`) —
/// so the text is kept whole and the caller decides what to say.
fn storage(error: impl std::fmt::Display) -> VaultError {
    VaultError::Storage(error.to_string())
}

/// The production [`ToolConfigRows`]: an adapter over [`crate::models::ToolConfig`].
///
/// No SQL here, and none in `SqlCredentialStore` either — see the module header.
/// Each method is one [`bridge::call`] hop into one async verb of the model, which
/// is where the statement text, the id and the stamps now live.
///
/// Two of the model's five verbs are deliberately unused, and this is the place to
/// say why rather than let it look like an oversight:
///
/// * [`crate::models::ToolConfig::get_encrypted`] reaches the vault directly, and
///   reports a locked vault as a `laravel::Error`. The variant is recoverable in
///   principle: `laravel::Error::from` funnels anything that converts into an
///   `anyhow::Error` (`laravel-rust-core-0.2.0/src/error.rs:452-455`) and
///   `downcast_ref` reads it back out of that payload
///   (`laravel-rust-core-0.2.0/src/error.rs:237-243`, both under
///   `~/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/`). Routing through it
///   would still mean trusting an erased error for the one distinction this seam
///   exists to preserve, and it would make [`Envelope`] unreachable from production.
/// * [`crate::models::ToolConfig::set_encrypted`] seals through
///   [`crate::vault::encrypt_str`], which needs a migrated database, an initialized
///   vault and a `KDF_ITERATIONS`-round PBKDF2 (`src/vault.rs:26`) before it can
///   answer anything. Behind it sit the envelope shape, the re-key-differs-nonce
///   rule and all four locked-vault orderings — nine tests that would have no
///   surface at all.
///
/// Reaching for `get_value` and `set` keeps the statements in one owner and the
/// crypto behind a seam. The consequence to know about: `config_value` is now
/// encoded in two places, the model's `set_encrypted` and
/// [`SqlCredentialStore::set_encrypted`]. They agree today because both are
/// `base64(nonce || ciphertext || tag)` over the same [`crate::vault::encrypt_str`],
/// and [`tests::the_stored_value_is_base64_of_nonce_ciphertext_then_tag`] pins this
/// file's half. If a prefix or a version byte is ever added to the format, both
/// halves have to change together; the honest fix is to delete the model's two
/// encrypted verbs and let them call back into this store.
struct SqlRows;

impl ToolConfigRows for SqlRows {
    fn value_of(&self, tool_name: &str, key: &str) -> Result<Option<String>, VaultError> {
        let tool = String::from(tool_name);
        let config = String::from(key);
        // v1 `tool_config.py:64` — the sole read path, owned by the model at
        // `src/models/tool_configs.rs:111-112`. The inner `Result` is kept whole
        // rather than folded through [`bridge::call_result`], because a database
        // failure has to arrive at `get_encrypted`'s caller as an `Err`:
        // `tool_config.py:103` sits outside v1's `try`, so the model never treated
        // it as a missing row.
        bridge::call(
            async move { ToolConfig::get_value(&tool, &config).await.map_err(storage) },
            DB_BUDGET,
        )
        .map_err(storage)?
    }

    fn store(&self, tool_name: &str, key: &str, value: &str) -> Result<(), VaultError> {
        let tool = String::from(tool_name);
        let config = String::from(key);
        let stored = String::from(value);
        // One statement: `INSERT INTO tool_configs (id, tool_name, config_key,
        // config_value) VALUES (?, ?, ?, ?) ON CONFLICT(tool_name, config_key) DO
        // UPDATE SET config_value = excluded.config_value,
        // updated_at = datetime('now')` — v1 `tool_config.py:78-85`, held verbatim
        // by the model at `src/models/tool_configs.rs:136-140`.
        //
        // The id is minted *there* (`src/models/tool_configs.rs:76-82`) as 16
        // lowercase hex from `ring::rand::SystemRandom`, which is the shape of v1's
        // `secrets.token_hex(8)` (`tool_config.py:76`). Before the delegation this
        // file drew the id from `laravel::str::random`, whose alphabet is
        // 62-alphanumeric, so delegating is a fidelity gain as well as a dedup.
        //
        // v1 never inspects the affected-row count (`tool_config.py:78-85` executes
        // and moves on), so neither does this. The zero-count refusal that used to
        // live here was an over-tightening and it went with the SQL.
        bridge::call(
            async move {
                ToolConfig::set(&tool, &config, &stored)
                    .await
                    .map_err(storage)
            },
            DB_BUDGET,
        )
        .map_err(storage)?
    }

    fn drop_except(&self, tool_name: &str, keep: &[String]) -> Result<(), VaultError> {
        let tool = String::from(tool_name);
        let kept: Vec<String> = keep.to_vec();
        // The model's `delete_all` (`src/models/tool_configs.rs:211-217`) is one bulk
        // statement — `tool_name = ?` AND `config_key NOT IN (…)` — so this hop costs
        // one round trip and holds nothing. `keep` is forwarded unchanged, which is
        // what makes an empty list the uninstall wipe: with nothing kept the model adds
        // no predicate, so every row of the tool goes, reserved keys included, exactly
        // as v1 says at `tool_config.py:145-146`.
        //
        // The `u64` count is dropped because v1 never reads the cursor
        // (`tool_config.py:150-151`), which is what makes wiping an unknown tool a
        // success rather than an error.
        let _deleted = bridge::call(
            async move { ToolConfig::delete_all(&tool, &kept).await.map_err(storage) },
            DB_BUDGET,
        )
        .map_err(storage)??;
        Ok(())
    }
}

/// The production [`CredentialStore`].
///
/// Send + Sync and cheap to clone-share: hold it as
/// `Arc<dyn CredentialStore>` and hand it to
/// [`crate::agent::capability::store_credential`],
/// [`crate::agent::capability::load_credential`] and
/// [`crate::agent::capability::delete_credentials`], which own the logging and
/// the swallowing described above.
pub struct SqlCredentialStore {
    envelope: Arc<dyn Envelope>,
    rows: Arc<dyn ToolConfigRows>,
}

impl Default for SqlCredentialStore {
    fn default() -> Self {
        Self::new()
    }
}

impl SqlCredentialStore {
    /// The store as production runs it: the crate's vault, and the `tool_configs`
    /// table through [`crate::models::ToolConfig`] reached over [`bridge`].
    #[must_use]
    pub fn new() -> Self {
        Self {
            envelope: Arc::new(VaultEnvelope),
            rows: Arc::new(SqlRows),
        }
    }
}

impl SqlCredentialStore {
    /// The store over injected halves. Private to the crate and test-only in
    /// practice: production has one answer for both halves.
    #[cfg(test)]
    fn wired(envelope: Arc<dyn Envelope>, rows: Arc<dyn ToolConfigRows>) -> Self {
        Self { envelope, rows }
    }
}

/// v1 logs the same sentence whether the failure came from the vault or the
/// database, because one `try` covers both (`tool_config.py:129-139`), and then
/// re-raises (`tool_config.py:139`).
fn report_set(tool_name: &str, key: &str, error: &VaultError) {
    laravel::report(laravel::Error::msg(format!(
        "[ToolConfig] set_encrypted('{tool_name}', '{key}') failed: {error}"
    )));
}

impl CredentialStore for SqlCredentialStore {
    fn set_encrypted(&self, tool_name: &str, key: &str, value: &str) -> Result<(), VaultError> {
        // v1 `tool_config.py:130-132` — seal, base64, write. Order is the
        // contract: see the module doc.
        let outcome = self
            .envelope
            .seal(value)
            .map(|blob| STANDARD.encode(blob))
            .and_then(|stored| self.rows.store(tool_name, key, &stored));
        if let Err(error) = &outcome {
            report_set(tool_name, key, error);
        }
        outcome
    }

    fn get_encrypted(&self, tool_name: &str, key: &str) -> Result<Option<String>, VaultError> {
        // v1 `tool_config.py:103` sits outside the `try`, so a database failure
        // is this method's caller's problem and not a swallowed `None`.
        let Some(stored) = self.rows.value_of(tool_name, key)? else {
            // v1 `tool_config.py:104-105`: absent row, absent credential.
            return Ok(None);
        };
        // v1 `tool_config.py:106-108`: the decode is inside the `try` and runs
        // before the vault is consulted, so both an unbase64-able row and a
        // locked vault answer through the same handler at
        // `tool_config.py:109-116` — `Locked` re-raised, anything else `None`.
        let outcome = STANDARD
            .decode(&stored)
            .map_err(|error| {
                VaultError::InvalidPayload(format!("stored value is not base64: {error}"))
            })
            .and_then(|blob| {
                if self.envelope.unlocked() {
                    self.envelope.open(&blob)
                } else {
                    Err(VaultError::Locked)
                }
            });
        match outcome {
            Ok(plaintext) => Ok(Some(plaintext)),
            Err(error @ VaultError::Locked) => Err(error),
            Err(error) => {
                // v1 `tool_config.py:111-116` warns and returns None: a rotated
                // DEK is indistinguishable from a tampered row, and neither is a
                // reason to lose the capability silently.
                laravel::report(laravel::Error::msg(format!(
                    "[ToolConfig] get_encrypted('{tool_name}', '{key}') failed (returning None): {error}"
                )));
                Ok(None)
            }
        }
    }

    fn delete_all(&self, tool_name: &str, keep: &[String]) -> Result<(), VaultError> {
        // v1 `tool_config.py:141-151` catches nothing; `base.py:192-194` is the
        // layer that logs and swallows a delete that will not go.
        self.rows.drop_except(tool_name, keep)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Mutex, PoisonError};

    /// v1's `tool_configs` table as a script, and a log of the statements this
    /// module asked for. The log is the point: `keep` contents, statement counts,
    /// and "no statement at all when the vault refused" are only observable here,
    /// because a real sqlite file would answer the query and hide what was sent.
    #[derive(Default)]
    struct FakeRows {
        table: Mutex<BTreeMap<(String, String), String>>,
        statements: Mutex<Vec<String>>,
        fail_read: Mutex<Option<VaultError>>,
        fail_write: Mutex<Option<VaultError>>,
        fail_delete: Mutex<Option<VaultError>>,
    }

    /// Locks without `unwrap`, which this file does not use even in tests.
    fn held<T>(cell: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
        cell.lock().unwrap_or_else(PoisonError::into_inner)
    }

    impl FakeRows {
        /// A table already holding one row, bypassing the module's write path.
        fn seeded(tool: &str, key: &str, value: &str) -> Self {
            let rows = Self::default();
            held(&rows.table).insert((String::from(tool), String::from(key)), String::from(value));
            rows
        }

        fn statements(&self) -> Vec<String> {
            held(&self.statements).clone()
        }

        fn row(&self, tool: &str, key: &str) -> Option<String> {
            held(&self.table)
                .get(&(String::from(tool), String::from(key)))
                .cloned()
        }

        fn refusing(self, error: VaultError) -> Self {
            *held(&self.fail_read) = Some(error.clone());
            *held(&self.fail_write) = Some(error.clone());
            *held(&self.fail_delete) = Some(error);
            self
        }

        fn read_refusing(self, error: VaultError) -> Self {
            let rows = self;
            *held(&rows.fail_read) = Some(error);
            rows
        }
    }

    impl ToolConfigRows for FakeRows {
        fn value_of(&self, tool_name: &str, key: &str) -> Result<Option<String>, VaultError> {
            held(&self.statements).push(String::from("select"));
            if let Some(error) = held(&self.fail_read).clone() {
                return Err(error);
            }
            Ok(self.row(tool_name, key))
        }

        fn store(&self, tool_name: &str, key: &str, value: &str) -> Result<(), VaultError> {
            held(&self.statements).push(String::from("upsert"));
            if let Some(error) = held(&self.fail_write).clone() {
                return Err(error);
            }
            held(&self.table).insert(
                (String::from(tool_name), String::from(key)),
                String::from(value),
            );
            Ok(())
        }

        fn drop_except(&self, tool_name: &str, keep: &[String]) -> Result<(), VaultError> {
            held(&self.statements).push(format!("delete keep=[{}]", keep.join("|")));
            if let Some(error) = held(&self.fail_delete).clone() {
                return Err(error);
            }
            let keep: BTreeMap<String, ()> = keep.iter().cloned().map(|key| (key, ())).collect();
            held(&self.table).retain(|(tool, key), _| tool != tool_name || keep.contains_key(key));
            Ok(())
        }
    }

    /// The v1 envelope — `nonce || ciphertext || tag`, AES-256-GCM — driven with a
    /// key this test owns, for the reason given on [`Envelope`].
    ///
    /// Every byte comes from `crate::vault`: [`vault::seal`], [`vault::join`],
    /// [`vault::split`] and [`vault::open`] are the same four calls
    /// `vault::encrypt`/`vault::decrypt` make, so the shape asserted below is the
    /// crate's shape rather than a test's imitation of it.
    struct FakeVault {
        key: Vec<u8>,
        sealed: bool,
        draws: AtomicUsize,
    }

    impl FakeVault {
        fn unlocked(seed: u8) -> Self {
            Self {
                key: vec![seed; vault::DEK_LEN],
                sealed: false,
                draws: AtomicUsize::new(0),
            }
        }

        fn sealed() -> Self {
            Self {
                key: vec![7; vault::DEK_LEN],
                sealed: true,
                draws: AtomicUsize::new(0),
            }
        }

        /// A distinct 12-byte nonce per seal, standing in for the
        /// `os.urandom(_NONCE_SIZE)` at `vault_service.py:359`.
        fn next_nonce(&self) -> Vec<u8> {
            let draw = self.draws.fetch_add(1, Ordering::SeqCst);
            let mut nonce = vec![0u8; vault::NONCE_LEN];
            nonce[..8].copy_from_slice(&draw.to_le_bytes());
            nonce
        }
    }

    impl Envelope for FakeVault {
        fn unlocked(&self) -> bool {
            !self.sealed
        }

        fn seal(&self, value: &str) -> Result<Vec<u8>, VaultError> {
            if self.sealed {
                return Err(VaultError::Locked);
            }
            let nonce = self.next_nonce();
            let ciphertext_tag = vault::seal(&self.key, &nonce, value.as_bytes())?;
            Ok(vault::join(&nonce, &ciphertext_tag))
        }

        fn open(&self, blob: &[u8]) -> Result<String, VaultError> {
            if self.sealed {
                return Err(VaultError::Locked);
            }
            let (nonce, ciphertext_tag) = vault::split(blob)
                .ok_or_else(|| VaultError::InvalidPayload(String::from("blob is too short")))?;
            let plaintext = vault::open(&self.key, nonce, ciphertext_tag)?;
            String::from_utf8(plaintext.to_vec())
                .map_err(|error| VaultError::InvalidPayload(error.to_string()))
        }
    }

    /// A store over an unlocked vault and an empty scripted table.
    fn pair() -> (SqlCredentialStore, Arc<FakeRows>, Arc<FakeVault>) {
        let rows = Arc::new(FakeRows::default());
        let envelope = Arc::new(FakeVault::unlocked(3));
        let store = SqlCredentialStore::wired(
            Arc::clone(&envelope) as Arc<dyn Envelope>,
            Arc::clone(&rows) as Arc<dyn ToolConfigRows>,
        );
        (store, rows, envelope)
    }

    #[test]
    fn the_stored_value_is_base64_of_nonce_ciphertext_then_tag() {
        let (store, rows, _) = pair();
        // 12 bytes, so the arithmetic is visible: v1's blob is 12 + 12 + 16.
        let secret = "0123456789ab";

        store
            .set_encrypted("mail", "password", secret)
            .expect("the store writes");
        let stored = rows.row("mail", "password").expect("the row landed");

        // v1 `tool_config.py:131` is a plain `b64encode(...).decode()`: standard
        // alphabet, padded, no `gcm:` or any other prefix. Cross-checked against
        // the shipped interpreter — the same 12-byte plaintext over the same
        // envelope yields 56 characters, of the 4/3 rule for a 40-byte blob.
        assert_eq!(
            stored.len(),
            56,
            "base64 of a 40-byte blob is 56 characters"
        );
        assert!(!stored.starts_with("gcm:"), "v1 writes no prefix at all");
        assert!(
            stored
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '+' || c == '/' || c == '=')
        );

        let blob = STANDARD.decode(&stored).expect("the stored value decodes");
        assert_eq!(blob.len(), vault::NONCE_LEN + secret.len() + vault::TAG_LEN);

        // The three parts, in v1's order (`vault_service.py:359-361`).
        let (nonce, ciphertext_tag) = vault::split(&blob).expect("the blob carries a nonce");
        assert_eq!(nonce.len(), vault::NONCE_LEN);
        assert_eq!(ciphertext_tag.len(), secret.len() + vault::TAG_LEN);
        assert_ne!(
            &blob[..secret.len()],
            secret.as_bytes(),
            "the ciphertext is not the plaintext"
        );

        // `vault::open` verifying the tag is what pins the tag's *position*: it
        // reads the authentication tag from the tail of `ciphertext_tag`, so a
        // reordered, truncated, or extra-prefixed envelope fails the tag check
        // here instead of passing on the wrong shape. The key is the one
        // `FakeVault::unlocked(3)` was built with (`src/vault.rs:16`).
        let recovered = vault::open(&[3u8; vault::DEK_LEN], nonce, ciphertext_tag)
            .expect("the envelope verifies under the key that sealed it");
        assert_eq!(
            &recovered[..],
            secret.as_bytes(),
            "nonce, ciphertext and tag are in v1's order"
        );
    }

    #[test]
    fn an_empty_credential_still_costs_the_full_envelope() {
        let (store, rows, _) = pair();

        store
            .set_encrypted("mail", "token", "")
            .expect("an empty secret is still a secret");
        let stored = rows.row("mail", "token").expect("the row landed");

        // v1 seals nothing but still writes a nonce and a tag: 12 + 0 + 16 = 28
        // bytes, 40 base64 characters. `vault_service.py:359-361` does not skip
        // empty input, so neither may this module.
        assert_eq!(stored.len(), 40);
        assert_eq!(STANDARD.decode(&stored).expect("decodes").len(), 28);
        assert_eq!(
            store.get_encrypted("mail", "token").expect("reads"),
            Some(String::new())
        );
    }

    #[test]
    fn the_same_secret_writes_a_different_row_each_time() {
        let (store, rows, _) = pair();

        store
            .set_encrypted("mail", "password", "hunter2")
            .expect("first write");
        let first = rows.row("mail", "password").expect("first row");
        store
            .set_encrypted("mail", "password", "hunter2")
            .expect("second write");
        let second = rows.row("mail", "password").expect("second row");

        // v1 draws `os.urandom(_NONCE_SIZE)` per call (`vault_service.py:359`), so
        // two writes of one secret cannot produce one ciphertext. A fixed nonce
        // here would be a nonce-reuse bug in AES-GCM, not a cosmetic difference.
        assert_ne!(first, second);
        assert_eq!(
            store.get_encrypted("mail", "password").expect("reads"),
            Some(String::from("hunter2"))
        );
    }

    #[test]
    fn set_encrypted_takes_plaintext_and_not_a_blob() {
        let (store, rows, _) = pair();
        let secret = "hunter2";

        store
            .set_encrypted("mail", "password", secret)
            .expect("the store writes");

        // The trait method is named for what lands in the row, not for its
        // argument: `tool_config.py:130-132` encrypts the value it was handed. If
        // this module treated its input as already-encrypted it would either copy
        // the plaintext across or double-wrap it, and both fail here.
        assert_ne!(rows.row("mail", "password").expect("a row"), secret);
        assert_eq!(
            store.get_encrypted("mail", "password").expect("reads"),
            Some(String::from(secret))
        );
    }

    #[test]
    fn a_round_trip_recovers_the_secret_through_the_trait_object() {
        let (store, _rows, _) = pair();
        let store: Arc<dyn CredentialStore> = Arc::new(store);

        // The registration wave holds `Arc<dyn CredentialStore>`, so the trait
        // object has to answer all three methods, not just the inherent ones.
        store
            .set_encrypted("telegram", "bot_token", "a:b-c")
            .expect("the store writes");
        assert_eq!(
            store
                .get_encrypted("telegram", "bot_token")
                .expect("the store reads"),
            Some(String::from("a:b-c"))
        );
        store
            .delete_all("telegram", &[])
            .expect("the store deletes");
        assert_eq!(
            store
                .get_encrypted("telegram", "bot_token")
                .expect("the store reads"),
            None
        );
    }

    #[test]
    fn a_locked_vault_refuses_to_store_and_costs_no_statement() {
        let rows = Arc::new(FakeRows::default());
        let store = SqlCredentialStore::wired(
            Arc::new(FakeVault::sealed()),
            Arc::clone(&rows) as Arc<dyn ToolConfigRows>,
        );

        // Matched on the variant rather than the text: the enum is public API here
        // and `Display` wording is v2's own, not v1's.
        assert!(matches!(
            store.set_encrypted("mail", "password", "hunter2"),
            Err(VaultError::Locked)
        ));
        // v1 `tool_config.py:130` seals before `tool_config.py:132` writes. A
        // store that wrote first would put a plaintext credential on disk, so the
        // statement log is the assertion that matters here, not the error text.
        assert!(
            rows.statements().is_empty(),
            "a sealed vault must not reach the database"
        );
    }

    #[test]
    fn a_locked_vault_is_reported_locked_rather_than_absent() {
        // A row this module's own write path could not have made (it would have
        // been refused), but exactly the row a re-sealed vault leaves behind.
        let (store, rows, vault) = pair();
        store
            .set_encrypted("mail", "password", "hunter2")
            .expect("the store writes");
        drop(vault);

        let locked = SqlCredentialStore::wired(
            Arc::new(FakeVault::sealed()),
            Arc::clone(&rows) as Arc<dyn ToolConfigRows>,
        );
        let read = locked.get_encrypted("mail", "password");

        // v1 re-raises (`tool_config.py:109-110`) and `base.py:171-173` re-raises
        // again, so the user is told to unlock. Returning None here would read as
        // "never configured" and invite them to wipe the account by re-authing.
        assert!(matches!(read, Err(VaultError::Locked)));
    }

    #[test]
    fn an_absent_row_reads_as_none_even_while_locked() {
        let rows = Arc::new(FakeRows::default());
        let store = SqlCredentialStore::wired(
            Arc::new(FakeVault::sealed()),
            Arc::clone(&rows) as Arc<dyn ToolConfigRows>,
        );

        // v1 `tool_config.py:103-105`: `get_value` runs and returns None before
        // the vault is consulted at all, so an absent credential is absent.
        assert_eq!(
            store
                .get_encrypted("mail", "password")
                .expect("absent is not locked"),
            None
        );
        assert_eq!(rows.statements(), vec![String::from("select")]);
    }

    #[test]
    fn a_row_that_is_not_base64_reads_as_absent_on_a_locked_vault() {
        let rows = Arc::new(FakeRows::seeded("mail", "password", "not base64 at all!"));
        let store = SqlCredentialStore::wired(
            Arc::new(FakeVault::sealed()),
            Arc::clone(&rows) as Arc<dyn ToolConfigRows>,
        );

        // v1 decodes at `tool_config.py:107` *before* it reaches the vault at
        // `tool_config.py:108`, so a row that is not base64 is caught by the
        // handler at `tool_config.py:111-116` even on a locked vault and never
        // gets to raise `VaultLockedError`. The order is not incidental: it is why
        // the `unlocked()` guard sits inside the decode chain and not above it.
        assert_eq!(
            store
                .get_encrypted("mail", "password")
                .expect("a broken row is absent"),
            None
        );
    }

    #[test]
    fn a_short_blob_reads_as_absent_and_not_as_a_panic() {
        // Valid base64 of 20 bytes: shorter than `nonce + tag`, so v1's
        // `blob[:12]` / `blob[12:]` slicing (`vault_service.py:374-375`) yields an
        // empty tag and `AESGCM.decrypt` raises (`vault_service.py:378-379`), which
        // `tool_config.py:111-116` turns into None.
        let blob = STANDARD.encode([9u8; 20]);
        let (store, rows, _) = pair();
        let rows = Arc::clone(&rows);
        *held(&rows.table) = BTreeMap::from([(
            (String::from("mail"), String::from("password")),
            blob.clone(),
        )]);

        assert_eq!(
            store
                .get_encrypted("mail", "password")
                .expect("a short blob is absent"),
            None
        );
    }

    #[test]
    fn a_tampered_ciphertext_reads_as_absent() {
        let (store, rows, _) = pair();
        store
            .set_encrypted("mail", "password", "hunter2")
            .expect("the store writes");
        let stored = rows.row("mail", "password").expect("a row");
        let mut blob = STANDARD.decode(&stored).expect("decodes");
        let last = blob.len() - 1;
        blob[last] ^= 0xff; // corrupt the authentication tag
        *held(&rows.table) = BTreeMap::from([(
            (String::from("mail"), String::from("password")),
            STANDARD.encode(&blob),
        )]);

        // v1 `vault_service.py:378-379` folds any cipher failure into a
        // `ValueError`, and `tool_config.py:111-116` answers None. Surfacing it as
        // an error instead would make a rotated DEK look like a database outage.
        assert_eq!(
            store
                .get_encrypted("mail", "password")
                .expect("a tampered row is absent"),
            None
        );
    }

    #[test]
    fn a_row_sealed_under_another_key_reads_as_absent() {
        let (store, rows, _) = pair();
        store
            .set_encrypted("mail", "password", "hunter2")
            .expect("the store writes");

        // v1 documents this exact case — "the vault has been re-initialised and the
        // DEK has rotated" (`tool_config.py:92-93`) — as a None, not an error.
        let other = SqlCredentialStore::wired(
            Arc::new(FakeVault::unlocked(9)),
            Arc::clone(&rows) as Arc<dyn ToolConfigRows>,
        );
        assert_eq!(
            other
                .get_encrypted("mail", "password")
                .expect("another DEK is absent"),
            None
        );
    }

    #[test]
    fn a_failing_read_is_an_error_and_not_a_missing_credential() {
        let rows = Arc::new(
            FakeRows::default().read_refusing(VaultError::Storage(String::from("no such table"))),
        );
        let store = SqlCredentialStore::wired(
            Arc::new(FakeVault::unlocked(3)),
            Arc::clone(&rows) as Arc<dyn ToolConfigRows>,
        );

        // v1's `get_value` at `tool_config.py:103` sits outside the `try` that
        // starts at `tool_config.py:106`, so a database failure leaves the model as
        // an exception. Answering None here would tell every capability that it was
        // never configured, which is the failure mode that wipes live credentials.
        // The storage half has to arrive as an error, not folded into `None`.
        assert!(matches!(
            store.get_encrypted("mail", "password"),
            Err(VaultError::Storage(_))
        ));
    }

    #[test]
    fn a_failing_write_and_a_failing_delete_both_propagate() {
        let rows =
            Arc::new(FakeRows::default().refusing(VaultError::Storage(String::from("readonly"))));
        let store = SqlCredentialStore::wired(
            Arc::new(FakeVault::unlocked(3)),
            Arc::clone(&rows) as Arc<dyn ToolConfigRows>,
        );

        // v1 `tool_config.py:133-139` logs and re-raises anything the write path
        // does, and `tool_config.py:141-151` has no handler at all. Both halves of
        // the swallow live one layer up, in `base.py:139-144` and
        // `base.py:192-194`.
        assert!(store.set_encrypted("mail", "password", "hunter2").is_err());
        assert!(store.delete_all("mail", &[]).is_err());
    }

    #[test]
    fn delete_all_honours_the_keep_list() {
        let (store, rows, _) = pair();
        store
            .set_encrypted("mail", "password", "p")
            .expect("write 1");
        store.set_encrypted("mail", "host", "h").expect("write 2");
        store.set_encrypted("mail", "port", "1").expect("write 3");
        let survivor = rows.row("mail", "host").expect("the kept row exists");

        let keep = vec![String::from("host")];
        store.delete_all("mail", &keep).expect("the store deletes");

        // v1 `tool_config.py:148-149` chains one `config_key != ?` per kept key, so
        // the list this module hands the driver is the whole of v1's `keep`.
        assert_eq!(
            rows.statements().last().expect("a delete was issued"),
            "delete keep=[host]"
        );
        assert_eq!(
            rows.row("mail", "host"),
            Some(survivor),
            "a kept key survives the wipe untouched"
        );
        assert_eq!(rows.row("mail", "password"), None);
        assert_eq!(rows.row("mail", "port"), None);
    }

    #[test]
    fn delete_all_with_nothing_kept_wipes_every_row_of_the_tool() {
        let (store, rows, _) = pair();
        store
            .set_encrypted("mail", "password", "p")
            .expect("write 1");
        store.set_encrypted("mail", "host", "h").expect("write 2");
        store
            .set_encrypted("telegram", "bot_token", "t")
            .expect("write 3");

        store
            .delete_all("mail", &[])
            .expect("the uninstall wipe runs");

        // v1 `tool_config.py:145-146`: with nothing kept this is the uninstall wipe,
        // and the loop at `tool_config.py:148` adds no filter. The guard matters for
        // more than tidiness — `NOT IN ()` is not SQL any driver would take.
        assert_eq!(
            rows.statements().last().expect("a delete was issued"),
            "delete keep=[]"
        );
        assert_eq!(rows.row("mail", "password"), None);
        assert_eq!(rows.row("mail", "host"), None);
        assert!(
            rows.row("telegram", "bot_token").is_some(),
            "another tool's rows are not this call's business"
        );
    }

    #[test]
    fn deleting_an_unknown_tool_is_not_an_error() {
        let (store, rows, _) = pair();

        // v1 issues the delete whatever matches (`tool_config.py:147-151`) and never
        // reads the count, so a disconnect for a tool that stored nothing succeeds.
        // "Zero results" is not "absent" as an error — the same ruling the rest of
        // the port carries.
        store
            .delete_all("nope", &[String::from("key")])
            .expect("zero rows deleted is success");
        assert_eq!(rows.statements(), vec![String::from("delete keep=[key]")]);
    }

    #[test]
    fn each_method_costs_exactly_one_hop_into_the_store() {
        let (store, rows, _) = pair();

        // The number the registration wave needs, measured rather than assumed: one
        // call into the rows seam per public method, which is what bounds the work
        // the bridge has to do. Here it happens to equal the statement count as well,
        // because all three model verbs are single statements
        // (`src/models/tool_configs.rs:111-112`, `:136-140`, `:211-217`) — the same
        // shape v1 has at `tool_config.py:64`, `:78-85` and `:147-151`.
        store.set_encrypted("mail", "password", "p").expect("write");
        assert_eq!(rows.statements(), vec![String::from("upsert")]);
        assert!(
            store
                .get_encrypted("mail", "password")
                .expect("read")
                .is_some()
        );
        assert_eq!(
            rows.statements(),
            vec![String::from("upsert"), String::from("select")]
        );
        store
            .delete_all("mail", &[String::from("keep")])
            .expect("delete");
        assert_eq!(
            rows.statements(),
            vec![
                String::from("upsert"),
                String::from("select"),
                String::from("delete keep=[keep]")
            ]
        );
    }

    #[test]
    fn a_rekey_updates_the_row_instead_of_replacing_it() {
        let (store, rows, _) = pair();
        store
            .set_encrypted("mail", "password", "first")
            .expect("write 1");
        store
            .set_encrypted("mail", "password", "second")
            .expect("write 2");

        // This is now a claim about *this* module, not about SQL: the store hands the
        // new secret straight down as one `store` call and never reads the old row or
        // deletes it first. The upsert itself belongs to the model
        // (`src/models/tool_configs.rs:136-140`, v1 `tool_config.py:78-85`), which
        // pins its own clause text. What this catches is a regression back to a
        // read-modify-write here — the shape that would have needed the bridge to
        // offer an atomic unit it does not have.
        assert_eq!(
            rows.statements(),
            vec![String::from("upsert"), String::from("upsert")],
            "a second write of one key must not read or delete first"
        );
        assert_eq!(
            store.get_encrypted("mail", "password").expect("read"),
            Some(String::from("second"))
        );
    }

    /// A second table fake whose every statement is *bridged*, so the flow proven
    /// below is the flow production takes — sync caller, `bridge::call`, worker
    /// runtime — and not just the store's own logic.
    ///
    /// This is what a plain fake cannot show: `FakeRows` answers synchronously, so
    /// a test written against it would pass even if the bridge were replaced by the
    /// `Handle::current().block_on(..)` panic that [`bridge`] exists to avoid.
    struct BridgedRows {
        inner: Arc<FakeRows>,
    }

    impl Default for BridgedRows {
        fn default() -> Self {
            Self {
                inner: Arc::new(FakeRows::default()),
            }
        }
    }

    impl ToolConfigRows for BridgedRows {
        fn value_of(&self, tool_name: &str, key: &str) -> Result<Option<String>, VaultError> {
            // Owned arguments for the same reason `SqlRows` needs them: a bridged
            // future must be `'static`, so nothing here may borrow `self`.
            let rows = Arc::clone(&self.inner);
            let (tool, config) = (String::from(tool_name), String::from(key));
            bridge::call(async move { rows.value_of(&tool, &config) }, DB_BUDGET)
                .map_err(storage)?
        }

        fn store(&self, tool_name: &str, key: &str, value: &str) -> Result<(), VaultError> {
            let rows = Arc::clone(&self.inner);
            let (tool, config, stored) = (
                String::from(tool_name),
                String::from(key),
                String::from(value),
            );
            bridge::call(
                async move { rows.store(&tool, &config, &stored) },
                DB_BUDGET,
            )
            .map_err(storage)?
        }

        fn drop_except(&self, tool_name: &str, keep: &[String]) -> Result<(), VaultError> {
            let rows = Arc::clone(&self.inner);
            let (tool, kept) = (String::from(tool_name), keep.to_vec());
            bridge::call(async move { rows.drop_except(&tool, &kept) }, DB_BUDGET)
                .map_err(storage)?
        }
    }

    /// Every statement this module issues is handed to the bridge, so a sync
    /// caller that is itself inside a running tokio runtime — the case
    /// `src/services/bridge.rs:19` says is a panic rather than a slowdown — has to
    /// answer. This is the database equivalent of
    /// `src/services/bridge.rs:233` (`bridging_from_inside_another_runtime_does_not_panic`),
    /// which today covers HTTP only, and it is the first DB consumer of the bridge.
    #[test]
    fn the_store_answers_from_inside_a_running_runtime() {
        let rows = Arc::new(BridgedRows::default());
        let store: Arc<dyn CredentialStore> = Arc::new(SqlCredentialStore::wired(
            Arc::new(FakeVault::unlocked(3)) as Arc<dyn Envelope>,
            Arc::clone(&rows) as Arc<dyn ToolConfigRows>,
        ));
        let outer = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("a runtime to stand inside");
        let started = std::time::Instant::now();

        let outcome = outer.block_on(async {
            // A real await first, so a runtime handle is demonstrably live on this
            // thread when the sync store below reaches the bridge.
            tokio::time::sleep(Duration::from_millis(5)).await;
            let written = store
                .set_encrypted("mail", "host", "inside")
                .and_then(|()| store.get_encrypted("mail", "host"));
            let wiped = store.delete_all("mail", &[String::from("other")]);
            (written, wiped)
        });

        assert_eq!(outcome.0, Ok(Some(String::from("inside"))));
        assert_eq!(outcome.1, Ok(()));
        assert_eq!(
            rows.inner.statements(),
            vec![
                String::from("upsert"),
                String::from("select"),
                String::from("delete keep=[other]")
            ]
        );
        // Answered, not budgeted out: `DB_BUDGET` is 30 seconds, so a hang would
        // show here as a ten-second test rather than a passing one.
        assert!(
            started.elapsed() < Duration::from_secs(10),
            "the bridge stalled for {:?}",
            started.elapsed()
        );
    }

    /// The same jump with the production halves — [`VaultEnvelope`] and
    /// [`SqlRows`] — so the assertion covers the glue this lane wrote, not a
    /// stand-in for it.
    ///
    /// There is no database in this test binary, so the honest expectation is a
    /// storage error naming the missing connection; what is *not* acceptable, and
    /// what this test fails on, is a panic or a `DB_BUDGET` timeout. A bridged
    /// query that cannot run must still come back as data, because
    /// `get_encrypted`'s caller reports it and moves on
    /// (`/Users/dylangrech/.chalie/app/backend/capabilities/base.py:175-179`).
    ///
    /// Two of the three adapter methods are reachable here. `get_encrypted` and
    /// `delete_all` both go straight to [`SqlRows`], and the errors must be
    /// [`VaultError::Storage`] — the variant that means "the store, not the crypto"
    /// — which is what proves the hop ran rather than being short-circuited.
    /// `set_encrypted` is *not* reachable: this binary has no unlocked vault, so the
    /// seal fails first and [`SqlRows::store`] is never called. The write path, and
    /// the transaction inside `delete_all`, need a database-backed test.
    #[test]
    fn a_bridged_database_call_answers_from_inside_a_running_runtime() {
        let store: Arc<dyn CredentialStore> = Arc::new(SqlCredentialStore::new());
        let outer = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("a runtime to stand inside");
        let started = std::time::Instant::now();

        let read = outer.block_on(async {
            tokio::time::sleep(Duration::from_millis(5)).await;
            store.get_encrypted("mail", "password")
        });
        let wiped = outer.block_on(async {
            tokio::time::sleep(Duration::from_millis(5)).await;
            store.delete_all("mail", &[])
        });

        assert!(
            !matches!(read, Ok(Some(_))),
            "a credential cannot have been read: this test binary opens no database"
        );
        assert!(
            matches!(read, Err(VaultError::Storage(_))),
            "a bridged SELECT must answer as storage, not as {read:?}"
        );
        assert!(
            matches!(wiped, Err(VaultError::Storage(_))),
            "a bridged DELETE must answer as storage, not as {wiped:?}"
        );
        assert!(
            started.elapsed() < Duration::from_secs(10),
            "the bridge stalled for {:?}",
            started.elapsed()
        );
    }
}
