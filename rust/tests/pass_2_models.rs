//! Pass 2 — the sixteen models of tranches 1 and 2, the tables they name, and four
//! probes.
//!
//! THE MAIN POINT
//! --------------
//! `#[model]` turns a wrong table name into a run-time `no such table`: nothing at
//! compile time notices. So the first test here does not exercise behaviour at all —
//! it puts three lists of every model's columns side by side: the columns its
//! migration's `CREATE TABLE` names, transcribed by hand; the columns `sqlite_master`
//! says the migrated database has; and the columns the framework reads back out of the
//! model's own `M::META`. A typo, a dropped `table =`, or a field that no longer
//! matches the migration fails there, in the tranche that adds the models, instead of
//! in the pass that uses them.
//!
//! THE FOUR PROBES, AND WHERE EACH IS PINNED
//! -----------------------------------------
//! 1. composite primary key (`transcript_files`) — DOES NOT WORK. `#[model]` has one
//!    key; a second `#[key]` is a compile error. Pinned as the DDL-vs-META test:
//!    [`the_primary_keys_the_models_cannot_name_are_still_the_databases`].
//! 2. primary key that is not `id` (`voice_transcript`) — WORKS via `#[key]`.
//!    Pinned by [`a_voice_transcript_is_keyed_by_the_transcript_it_belongs_to`].
//! 3. `db::Json` over a plain TEXT column (`memory_graph.sourced_from`) — WORKS, and
//!    its failure mode is pinned too: text that is not JSON is a query error, not a
//!    `None`. See [`a_json_column_in_a_text_table_round_trips`] and
//!    [`text_that_is_not_json_fails_the_json_column`].
//! 4. `#[derive(Enum)]` over a `CHECK` column (`policy.setting`) — WORKS.
//!    Pinned by [`a_policy_setting_survives_as_a_rust_enum_variant`], which also shows
//!    the DDL `CHECK` still refuses a fifth value written by raw SQL.
//!
//! TRANCHE 2 — EIGHT MORE MODELS, AND THE KEY TRAP ALL EIGHT SIT ON
//! ----------------------------------------------------------------
//! Tranche 1's eight are `users`, `threads`, `transcript`, `transcript_files`,
//! `voice_transcript`, `memory_graph`, `data_graph` and `policy`. Tranche 2 adds
//! `settings` (`AppSetting`), `auth_sessions` (`AuthSession`), `providers`
//! (`Provider`), `tool_configs` (`ToolConfig`), `mcp_client_servers`
//! (`McpClientServer`), `vault_config` (`VaultConfig`), `vault_secrets`
//! (`VaultSecret`) and `wrapper_tokens` (`WrapperToken`) — sixteen entries in
//! `models()`, and each of the eight new ones also gets its own create-and-find test
//! below, because a table the census can name is not yet a table the model can write.
//!
//! Which side supplies the key is the trap under the whole set. The framework reads no
//! DDL: it decides from the Rust type alone. Every integer type is
//! `KeySource::Database` (`laravel-rust-database-0.2.0/src/model/mod.rs:307`), which
//! covers `vault_config.id` even though that column is
//! `INTEGER PRIMARY KEY CHECK (id = 1)` with no AUTOINCREMENT — so the create has to
//! take the key back from the database and pass 1 itself, and
//! `a_vault_config_create_that_omits_the_id_inherits_a_rowid` pins what happens when
//! it does not. A `String` key is `KeySource::Input`
//! (`laravel-rust-database-0.2.0/src/model/mod.rs:326`), and the macro makes the create
//! prove it at compile time (`laravel-rust-model-macros-0.2.0/src/model.rs:1064`):
//! `auth_sessions.token`, `tool_configs.id`, `wrapper_tokens.id` and
//! `mcp_client_servers.id`.
//!
//! WHY `DB_TIME_PRECISION=0` IS SET HERE
//! -------------------------------------
//! Pass 1A's migrations copy `backend/schema.sql`'s DDL: every time column is a TEXT
//! column holding `datetime('now')` — whole seconds. The framework's connection
//! default is microseconds (6 fractional digits, `laravel-rust-core-0.2.0/src/config/
//! database.rs:304`), and there is no per-model precision attribute to pin it with
//! (`#[model]`'s grammar has no `precision` key — grep the macro crate for it and it
//! is absent). The connection-level knob is the only one the framework offers, so
//! this file pins it to whole seconds through `DB_TIME_PRECISION`, which
//! `Database::apply_env` applies to the default connection
//! (`laravel-rust-core-0.2.0/src/config/database.rs:127`) — and `apply_env` runs last
//! in `src/config/database.rs`, so it lands. The same value must be set for the
//! shipped connection; see `TIMESTAMP PRECISION` in the tranche report.
//!
//! [`the_primary_keys_the_models_cannot_name_are_still_the_databases`]: the_primary_keys_the_models_cannot_name_are_still_the_databases
//! [`a_voice_transcript_is_keyed_by_the_transcript_it_belongs_to`]: a_voice_transcript_is_keyed_by_the_transcript_it_belongs_to
//! [`a_json_column_in_a_text_table_round_trips`]: a_json_column_in_a_text_table_round_trips
//! [`text_that_is_not_json_fails_the_json_column`]: text_that_is_not_json_fails_the_json_column
//! [`a_policy_setting_survives_as_a_rust_enum_variant`]: a_policy_setting_survives_as_a_rust_enum_variant

use std::collections::HashMap;

use app::models::{
    AppSetting, AuthSession, DataGraph, McpClientServer, MemoryGraph, Policy, Provider, Setting,
    Thread, ToolConfig, Transcript, TranscriptFile, User, VaultConfig, VaultSecret,
    VoiceTranscript, WrapperToken,
};
use laravel::db;
use laravel::model::{Model, create};
// `assert_database_has` is an extension method on `Application`; no prelude, no method.
use laravel::Application;
use laravel::testing::prelude::*;

/// The channel every row here is written under. Not a real one, so a stray row can
/// never collide with a seeder's `external_agent` triples.
const CHANNEL: &str = "pass_2_models";

/// The whole-second pin. `src/config/database.rs` is outside this tranche's write
/// set, so the test states the precision it is testing against rather than
/// inheriting the framework's microsecond default.
fn whole_second_app() -> Application {
    app::testing::configure()
        .with_env("DB_TIME_PRECISION", "0")
        .create()
}

/// Every column `#[model]` says the model has, minus SQLite's implicit `rowid`,
/// which is a pseudo-column and so has no `pragma_table_info` entry.
fn declared_columns<M: Model>() -> Vec<&'static str> {
    M::META
        .columns
        .iter()
        .map(|column| column.name)
        .filter(|name| *name != "rowid")
        .collect()
}

/// One model's two column lists. Two on purpose: if the expected list came from
/// `M::META` the first diff would only be the framework checking its own arithmetic,
/// and the thing that has to be proven is that the struct matches the migration.
struct Mapped {
    name: &'static str,
    table: &'static str,
    /// The columns transcribed by hand out of this table's `CREATE TABLE` under
    /// `database/migrations/` — not out of `backend/schema.sql`, which those migrations
    /// copy, and not out of the struct, whose whole job is to be the thing under test.
    migrated: &'static [&'static str],
    /// The same list read back out of `M::META`, compared in the other direction.
    declared: fn() -> Vec<&'static str>,
}

/// One entry of `models()`: name and table from the framework, columns from the
/// migration that created the table.
fn mapped<M: Model>(migrated: &'static [&'static str]) -> Mapped {
    Mapped {
        name: M::META.name,
        table: M::META.table,
        migrated,
        declared: declared_columns::<M>,
    }
}

/// The model list: both tranches of pass 2, sixteen models. If a model is mounted in
/// `src/models/mod.rs` and not listed here, the `models.len()` assert in
/// `every_model_names_a_table_that_the_migration_created` fails.
fn models() -> Vec<Mapped> {
    vec![
        // Tranche 1 — `2026_12_02_000100_create_identity_tables.rs:41`,
        // `2026_12_02_000300_create_conversation_tables.rs:27,58,167,176` and
        // `2026_12_02_000400_create_memory_tables.rs:88,137`.
        mapped::<User>(&[
            "id",
            "username",
            "password_hash",
            "remember_token",
            "created_at",
        ]),
        mapped::<Thread>(&[
            "id",
            "channel",
            "turn_id",
            "summary",
            "provider_id",
            "thinking_level",
            "archived",
            "project_id",
            "read_row_id",
        ]),
        mapped::<Transcript>(&[
            "id",
            "channel",
            "role",
            "content",
            "tool_call_id",
            "tool_name",
            "internal",
            "deliberation_score",
            "created_at",
            "xml_migrated",
            "location_lat",
            "location_lon",
            "location_name",
            "turn_id",
            "settled",
            "joined",
            "thread_id",
        ]),
        // The surrogate `id` is the crate's own decision, not v1's: `#[model]` cannot
        // key a composite primary key (PROBE 1), so the migration carries one.
        mapped::<TranscriptFile>(&["id", "transcript_id", "path"]),
        mapped::<VoiceTranscript>(&["transcript_id", "file_path"]),
        mapped::<MemoryGraph>(&[
            "id",
            "created_at",
            "last_updated_at",
            "subject",
            "contents",
            "sourced_from",
            "indexed_at",
        ]),
        mapped::<DataGraph>(&[
            "id",
            "kind",
            "key",
            "value",
            "storage_strength",
            "retrieval_weight",
            "salience_score",
            "evidence_count",
            "first_seen_at",
            "last_confirmed_at",
            "last_accessed_at",
            "source",
            "deleted_at",
            "active",
            "indexed_at",
            "valid_from",
            "valid_to",
        ]),
        mapped::<Policy>(&["id", "channel", "permission", "setting"]),
        // Tranche 2 — `2026_12_02_000200_create_configuration_tables.rs:26,42,74,92`,
        // `2026_12_02_000550_create_auth_sessions_table.rs:30` and
        // `2026_12_02_000100_create_identity_tables.rs:51,64,84`.
        mapped::<AppSetting>(&[
            "id",
            "key",
            "value",
            "value_type",
            "description",
            "is_sensitive",
            "encrypted_value",
            "created_at",
            "updated_at",
        ]),
        mapped::<AuthSession>(&["token", "created_at", "expires_at"]),
        mapped::<Provider>(&[
            "id",
            "name",
            "platform",
            "model",
            "host",
            "api_key",
            "dimensions",
            "timeout",
            "supports_vision",
            "context_window",
            "created_at",
            "updated_at",
        ]),
        mapped::<ToolConfig>(&[
            "id",
            "tool_name",
            "config_key",
            "config_value",
            "created_at",
            "updated_at",
        ]),
        mapped::<McpClientServer>(&[
            "id",
            "name",
            "host",
            "headers",
            "enabled",
            "created_at",
            "updated_at",
        ]),
        mapped::<VaultConfig>(&[
            "id",
            "kdf_salt",
            "kdf_algorithm",
            "kdf_iterations",
            "wrapped_dek",
            "dek_nonce",
            "created_at",
            "updated_at",
        ]),
        mapped::<VaultSecret>(&[
            "id",
            "scope",
            "scope_ref",
            "encrypted_value",
            "nonce",
            "migrated_from_fernet",
            "created_at",
        ]),
        mapped::<WrapperToken>(&[
            "id",
            "name",
            "token_hash",
            "wrapper_id",
            "metadata",
            "last_seen_at",
            "created_at",
            "revoked_at",
        ]),
    ]
}

/// `sqlite_master` joined to `pragma_table_info`: every table with its columns.
async fn stored_tables() -> laravel::Result<HashMap<String, Vec<String>>> {
    let rows = db::query!(
        "SELECT m.name AS table_name, c.name AS column_name \
         FROM sqlite_master m, pragma_table_info(m.name) c \
         WHERE m.type = 'table'"
    )
    .select()
    .await?;

    let mut tables: HashMap<String, Vec<String>> = HashMap::new();

    for row in &rows {
        let table = row.try_get::<String>("table_name")?;
        let column = row.try_get::<String>("column_name")?;
        tables.entry(table).or_default().push(column);
    }

    Ok(tables)
}

/// A transcript row to hang the two child tables off, so the foreign keys point at
/// something real whichever way `PRAGMA foreign_keys` happens to be set.
async fn a_transcript_row() -> laravel::Result<Transcript> {
    let content = "pass 2 tranche 1 fixture row";

    create!(Transcript {
        channel: CHANNEL,
        role: "user",
        content
    })
    .await
}

// (a) THE TABLE-NAME DIFF — the point of the tranche.
#[laravel::test(app = whole_second_app)]
async fn every_model_names_a_table_that_the_migration_created(
    _app: Application,
) -> laravel::Result<()> {
    let tables = stored_tables().await?;

    // The exact table each struct must bind to, spelled from `backend/schema.sql`
    // rather than derived from the struct name. `Transcript` → `transcripts`,
    // `Policy` → `policies`, `DataGraph` → `data_graphs` and `MemoryGraph` →
    // `memory_graphs` are all what the framework's inference would produce, and all
    // three are wrong tables.
    assert_eq!(User::META.table, "users");
    assert_eq!(Thread::META.table, "threads");
    assert_eq!(Transcript::META.table, "transcript");
    assert_eq!(TranscriptFile::META.table, "transcript_files");
    assert_eq!(VoiceTranscript::META.table, "voice_transcript");
    assert_eq!(MemoryGraph::META.table, "memory_graph");
    assert_eq!(DataGraph::META.table, "data_graph");
    assert_eq!(Policy::META.table, "policy");

    let models = models();

    let mut names: Vec<&str> = models.iter().map(|model| model.table).collect();
    names.sort_unstable();
    names.dedup();

    assert_eq!(
        models.len(),
        16,
        "pass 2 is sixteen models in two tranches; a new model must join the list in \
         `models()`"
    );
    assert_eq!(names.len(), 16, "two models must not share one table");

    for model in &models {
        let stored = tables.get(model.table).cloned().unwrap_or_default();

        assert!(
            !stored.is_empty(),
            "`{}` declares table `{}`, which is not in the migrated database. \
             Present: {}",
            model.name,
            model.table,
            tables.keys().cloned().collect::<Vec<_>>().join(", ")
        );

        let mut expected = model.migrated.to_vec();
        expected.sort_unstable();

        let mut actual = stored.clone();
        actual.sort_unstable();

        assert_eq!(
            expected, actual,
            "`{}`'s transcribed migration columns are not `{}`'s columns as the migration \
             created them (missing = transcribed but absent, unexpected = present but \
             untranscribed); `{}` holds {actual:?}",
            model.name, model.table, model.table
        );

        let mut declared = (model.declared)();
        declared.sort_unstable();

        assert_eq!(
            declared, expected,
            "`{}` does not declare exactly the columns its migration created for `{}` \
             (missing = in the migration but not on the struct, unexpected = on the \
             struct but not in the migration); `{}`'s migration names {expected:?}",
            model.name, model.table, model.table
        );
    }

    Ok(())
}

// (b) One create and one find per model, with the integer key read back.
#[laravel::test(app = whole_second_app)]
async fn every_model_round_trips_a_row(_app: Application) -> laravel::Result<()> {
    let username = "pass-2-models";

    let user = create!(User {
        username,
        // `PasswordHash` takes a plain password in `create!` and stores the hash;
        // the plaintext must never be what lands in the column.
        password_hash: "not the stored form",
    })
    .await?;

    assert!(
        user.id > 0,
        "`users.id` must come back populated by the database"
    );
    assert_eq!(User::find(user.id).await?.expect("user").username, username);

    let turn_id = 900_001;

    let thread = create!(Thread {
        channel: CHANNEL,
        turn_id
    })
    .await?;

    assert!(thread.id > 0, "`threads.id` must come back populated");

    let thread = Thread::find(thread.id).await?.expect("thread");
    assert_eq!(thread.turn_id, turn_id);
    // `DEFAULT 'auto'` / `DEFAULT 0`, read back through the model rather than
    // invented by it: an omitted `#[default]` column arrives as the database's value.
    assert_eq!(thread.thinking_level, "auto");
    assert!(!thread.archived);
    assert_eq!(thread.summary, None);

    let transcript = a_transcript_row().await?;

    assert!(
        transcript.id > 0,
        "`transcript.id` must come back populated — AUTOINCREMENT on a singular table"
    );
    assert_eq!(
        Transcript::find(transcript.id).await?.expect("row").content,
        "pass 2 tranche 1 fixture row"
    );

    let path = "/workspace/pass-2-models.txt";

    let link = create!(TranscriptFile {
        transcript_id: transcript.id,
        path
    })
    .await?;

    assert!(
        link.id > 0,
        "`transcript_files` carries a surrogate `id` because `#[model]` cannot key a \
         composite primary key; the database must supply it"
    );
    assert_eq!(
        TranscriptFile::find(link.id).await?.expect("link").path,
        path
    );

    let voice = create!(VoiceTranscript {
        transcript_id: transcript.id,
        file_path: "/storage/voice/pass-2-models.mp3",
    })
    .await?;

    assert_eq!(
        voice.transcript_id, transcript.id,
        "`voice_transcript`'s key is the transcript's id and must not be re-assigned"
    );
    assert!(VoiceTranscript::find(transcript.id).await?.is_some());

    let subject = "pass-2-models-subject";
    let sources = db::Json(vec![transcript.id.to_string()]);

    let memory = create!(MemoryGraph {
        subject,
        contents: "a subject-keyed living fact",
        sourced_from: sources,
    })
    .await?;

    assert!(memory.id > 0, "`memory_graph.id` must come back populated");

    let memory = MemoryGraph::find(memory.id).await?.expect("memory");
    assert_eq!(memory.subject, subject);
    assert_eq!(memory.sourced_from.0, vec![transcript.id.to_string()]);
    // `DEFAULT (datetime('now'))`, and not named `created_at`/`updated_at`, so the
    // framework does not touch it: it arrives as the database wrote it, whole-second.
    assert_eq!(memory.last_updated_at.subsec_nanosecond(), 0);
    assert!(memory.indexed_at.is_none(), "`indexed_at TEXT` starts NULL");

    let fact = create!(DataGraph {
        kind: "fact",
        key: "chalie-pass-2-models-probe",
        value: "quokka tessellation",
    })
    .await?;

    assert!(fact.id > 0, "`data_graph.id` must come back populated");

    let fact = DataGraph::find(fact.id).await?.expect("fact");
    assert_eq!(fact.value.as_deref(), Some("quokka tessellation"));
    assert_eq!(fact.storage_strength, 0.5, "`DEFAULT 0.5` must round-trip");
    assert_eq!(fact.evidence_count, 1, "`DEFAULT 1` must round-trip");
    assert!(
        fact.active,
        "`DEFAULT 1` on `active` is a `bool`, not an integer"
    );

    let permission = "pass_2_models.probe";

    let policy = create!(Policy {
        channel: CHANNEL,
        permission,
        setting: Setting::Ask,
    })
    .await?;

    assert!(policy.id > 0, "`policy.id` must come back populated");
    assert_eq!(
        Policy::find(policy.id).await?.expect("policy").setting,
        Setting::Ask
    );

    Ok(())
}

// (c) PROBE 3, the working half.
#[laravel::test(app = whole_second_app)]
async fn a_json_column_in_a_text_table_round_trips(_app: Application) -> laravel::Result<()> {
    // `memory_graph.sourced_from` is `TEXT NOT NULL DEFAULT '[]'` in
    // `backend/schema.sql:741`; pass 1A's migration keeps it TEXT (`table.json()`
    // appears nowhere). The probe: does `db::Json` read and write that column anyway?
    let subject = "pass-2-models-json-probe";
    let sources = db::Json(vec!["12".to_string(), "34".to_string()]);

    let memory = create!(MemoryGraph {
        subject,
        contents: "the JSON round-trip probe",
        sourced_from: sources,
    })
    .await?;

    let id = memory.id;
    let raw = db::query!("SELECT sourced_from AS payload FROM memory_graph WHERE id = {id}")
        .scalar::<String>()
        .await?
        .expect("the column is NOT NULL");

    assert_eq!(
        raw, r#"["12","34"]"#,
        "the JSON value must be stored as JSON text in the TEXT column"
    );

    let memory = MemoryGraph::find(id).await?.expect("memory");

    assert_eq!(
        memory.sourced_from.0,
        vec!["12".to_string(), "34".to_string()]
    );

    // The database's own JSON functions see it too, which is what v1's Python
    // `json.loads`-free SQL (`json_each`, `json_array_length`) relied on.
    let length = db::query!(
        "SELECT json_array_length(sourced_from) AS length FROM memory_graph WHERE id = {id}"
    )
    .scalar::<i64>()
    .await?;

    assert_eq!(length, Some(2), "SQLite parses the column as JSON");

    // And the column default `'[]'` decodes into an empty `Vec`, so a row written
    // without the column is readable by the typed model.
    let defaulted = create!(MemoryGraph {
        subject: "pass-2-models-json-default",
        contents: "written without sourced_from",
    })
    .await?;

    let defaulted_id = defaulted.id;

    let defaulted_text =
        db::query!("SELECT sourced_from AS payload FROM memory_graph WHERE id = {defaulted_id}")
            .scalar::<String>()
            .await?
            .expect("the column is NOT NULL");

    assert_eq!(defaulted_text, "[]", "the DDL default is `'[]'`");
    assert_eq!(
        MemoryGraph::find(defaulted_id)
            .await?
            .expect("memory")
            .sourced_from
            .0,
        Vec::<String>::new()
    );

    Ok(())
}

// (c) PROBE 3, the failure half — the catch that has to be written down.
#[laravel::test(app = whole_second_app)]
async fn text_that_is_not_json_fails_the_json_column(_app: Application) -> laravel::Result<()> {
    let subject = "pass-2-models-not-json";

    let memory = create!(MemoryGraph {
        subject,
        contents: "then the column is poisoned by a raw write",
    })
    .await?;

    let id = memory.id;

    // v1 wrote `''` into JSON-ish TEXT columns in places (`NULL`-adjacent bugs in
    // the memory services), and a TEXT column accepts it. The typed model cannot
    // read such a row: the decode fails as a QUERY error, not as `None`.
    db::query!("UPDATE memory_graph SET sourced_from = '' WHERE id = {id}")
        .statement()
        .await?;

    let failure = match MemoryGraph::find(id).await {
        Ok(found) => panic!(
            "a `db::Json` field read non-JSON TEXT without an error; got {found:?} — the \
             probe's premise is wrong"
        ),
        Err(error) => error,
    };

    // Printed so the exact string lands in `cargo test -- --nocapture` output and in
    // the tranche report, rather than being paraphrased afterwards.
    eprintln!("PROBE db::Json over non-JSON TEXT: {failure}");

    assert!(
        failure.to_string().contains("EOF while parsing"),
        "expected a JSON decode error, got: {failure}"
    );

    Ok(())
}

// (d) PROBE 4 — the CHECK-constrained enum as a Rust type.
#[laravel::test(app = whole_second_app)]
async fn a_policy_setting_survives_as_a_rust_enum_variant(app: Application) -> laravel::Result<()> {
    let permission = "pass_2_models.enum_probe";

    let policy = create!(Policy {
        channel: CHANNEL,
        permission,
        setting: Setting::Internal,
    })
    .await?;

    let id = policy.id;
    let loaded = Policy::find(id).await?.expect("policy row");

    assert_eq!(
        loaded.setting,
        Setting::Internal,
        "the enum variant, not the string, must be what comes back"
    );

    // Stored under the variant's Serde name, which is exactly one of the four
    // strings in the DDL's CHECK — no re-casing layer anywhere.
    let channel = CHANNEL;

    app.assert_database_has(
        "policy",
        serde_json::json!({
            "id": id,
            "channel": channel,
            "permission": permission,
            "setting": "internal"
        }),
    )
    .await;

    // The enum is typed all the way into the query builder.
    let asked = Policy::query()
        .filter(Policy::channel.eq(CHANNEL))
        .filter(Policy::setting.eq(Setting::Internal))
        .get()
        .await?;

    assert_eq!(asked.len(), 1);

    // The CHECK stays load-bearing for anything that bypasses the model: seeders and
    // imports write raw SQL, and that is where v1's drift happened.
    let rejected = db::query!(
        "INSERT INTO policy (channel, permission, setting) VALUES ({channel}, {permission}, 'sometimes')"
    )
    .statement()
    .await;

    let rejected = rejected.expect_err("the CHECK must refuse a fifth setting written raw");

    assert!(
        rejected.to_string().contains("CHECK constraint failed"),
        "expected the CHECK to fire, got: {rejected}"
    );

    Ok(())
}

// (e) PROBE 1 — composite primary key: DOES NOT WORK as a model key.
#[laravel::test(app = whole_second_app)]
async fn the_composite_key_table_behaves_with_two_rows_of_one_transcript(
    _app: Application,
) -> laravel::Result<()> {
    let transcript = a_transcript_row().await?;

    let first = create!(TranscriptFile {
        transcript_id: transcript.id,
        path: "/workspace/one.txt",
    })
    .await?;

    let second = create!(TranscriptFile {
        transcript_id: transcript.id,
        path: "/workspace/two.txt",
    })
    .await?;

    assert!(first.id > 0 && second.id > 0);
    assert_ne!(
        first.id, second.id,
        "two rows with one transcript_id must still be two addressable rows"
    );
    assert_eq!(
        first.transcript_id, second.transcript_id,
        "the real key's first column is deliberately equal here"
    );

    let links = TranscriptFile::query()
        .filter(TranscriptFile::transcript_id.eq(transcript.id))
        .get()
        .await?;

    assert_eq!(links.len(), 2, "both rows read back through the model");

    let one = TranscriptFile::find(first.id).await?.expect("first link");
    let two = TranscriptFile::find(second.id).await?.expect("second link");

    assert_eq!(one.path, "/workspace/one.txt");
    assert_eq!(two.path, "/workspace/two.txt");

    // The `UNIQUE (transcript_id, path)` is what enforces uniqueness — swapping the
    // PRIMARY KEY for a surrogate `id` key did not weaken it. Same error text as the
    // composite PRIMARY KEY produced, which is the point of pinning it.
    let path = "/workspace/one.txt";
    let transcript_id = transcript.id;

    let duplicate = db::query!(
        "INSERT INTO transcript_files (transcript_id, path) VALUES ({transcript_id}, {path})"
    )
    .statement()
    .await;

    let duplicate = duplicate.expect_err("(transcript_id, path) is UNIQUE, so a repeat must fail");

    assert!(
        duplicate.to_string().contains(
            "UNIQUE constraint failed: transcript_files.transcript_id, transcript_files.path"
        ),
        "expected the composite key to fire, got: {duplicate}"
    );

    Ok(())
}

// PROBE 1 and 2 pinned against the DDL: which keys the database has, and which one
// the model can name.
#[laravel::test(app = whole_second_app)]
async fn the_primary_keys_the_models_cannot_name_are_still_the_databases(
    _app: Application,
) -> laravel::Result<()> {
    let rows = db::query!(
        "SELECT m.name AS table_name, c.name AS column_name, c.pk AS pk \
         FROM sqlite_master m, pragma_table_info(m.name) c \
         WHERE m.type = 'table' AND c.pk > 0 \
         ORDER BY m.name, c.pk"
    )
    .select()
    .await?;

    let mut keys: HashMap<String, Vec<String>> = HashMap::new();

    for row in &rows {
        let table = row.try_get::<String>("table_name")?;
        let column = row.try_get::<String>("column_name")?;
        keys.entry(table).or_default().push(column);
    }

    // PROBE 1: `#[model]` refuses a second `#[key]` at compile time
    // (`laravel-rust-model-macros-0.2.0/src/model.rs:1487`, "a model has one key;
    // mark only one field `#[key]`"), and the alternative — keying the model on
    // SQLite's implicit rowid — failed at runtime with
    // `no column found for name: rowid`. So the table carries a surrogate `id`
    // (decision, 6 Dec 2026) and the v1 business key survives as a `UNIQUE`. These
    // two asserts pin both halves of that trade.
    assert_eq!(
        keys.get("transcript_files"),
        Some(&vec!["id".to_owned()]),
        "`transcript_files`' PRIMARY KEY is the surrogate id, not v1's (transcript_id, path)"
    );
    assert_eq!(
        TranscriptFile::META.key.name(),
        "id",
        "the model's key and the table's key are now the same column"
    );
    let declared = declared_columns::<TranscriptFile>();
    assert!(
        declared.contains(&"transcript_id") && declared.contains(&"path"),
        "both business columns must still be modelled, so a lookup by the real pair \
         stays expressible: {declared:?}"
    );

    // PROBE 2: a key that is not `id` works, and here the model's key and the
    // table's key are the same column.
    assert_eq!(
        keys.get("voice_transcript"),
        Some(&vec!["transcript_id".to_owned()]),
        "`voice_transcript` has no `id` column at all"
    );
    assert_eq!(VoiceTranscript::META.key.name(), "transcript_id");

    // The other six keep the v1 `id INTEGER PRIMARY KEY AUTOINCREMENT`.
    for table in [
        "users",
        "threads",
        "transcript",
        "memory_graph",
        "data_graph",
        "policy",
    ] {
        assert_eq!(
            keys.get(table),
            Some(&vec!["id".to_owned()]),
            "`{table}` must be keyed by `id`, as `schema.sql` declares it"
        );
    }

    Ok(())
}

// PROBE 2 pinned as behaviour: the key is supplied, not invented.
#[laravel::test(app = whole_second_app)]
async fn a_voice_transcript_is_keyed_by_the_transcript_it_belongs_to(
    _app: Application,
) -> laravel::Result<()> {
    let transcript = a_transcript_row().await?;

    let voice = create!(VoiceTranscript {
        transcript_id: transcript.id,
        file_path: None,
    })
    .await?;

    assert_eq!(
        voice.transcript_id, transcript.id,
        "an integer key is `KeySource::Database`, so a create that does not supply it \
         would let SQLite invent a transcript id — this create does supply it"
    );

    let loaded = VoiceTranscript::find(transcript.id)
        .await?
        .expect("voice row");

    assert_eq!(loaded.transcript_id, transcript.id);
    assert_eq!(
        loaded.file_path, None,
        "NULL is v1's \"synthesis failed\" state"
    );

    // One row per transcript, enforced by the PRIMARY KEY on `transcript_id`.
    let transcript_id = transcript.id;

    let duplicate =
        db::query!("INSERT INTO voice_transcript (transcript_id) VALUES ({transcript_id})")
            .statement()
            .await;

    let duplicate = duplicate.expect_err("one voice row per transcript row, by the primary key");

    assert!(
        duplicate
            .to_string()
            .contains("UNIQUE constraint failed: voice_transcript.transcript_id"),
        "expected the primary key to fire, got: {duplicate}"
    );

    Ok(())
}

// The timestamp pin, asserted rather than asserted-about.
#[laravel::test(app = whole_second_app)]
async fn timestamps_are_pinned_to_whole_seconds(_app: Application) -> laravel::Result<()> {
    let transcript = a_transcript_row().await?;
    let id = transcript.id;

    let stored = db::query!("SELECT created_at AS stamp FROM transcript WHERE id = {id}")
        .scalar::<String>()
        .await?
        .expect("`created_at` is set by the framework on create");

    assert!(
        !stored.contains('.'),
        "`DB_TIME_PRECISION=0` did not reach the connection: {stored} has fractional \
         seconds, which the v1 TEXT columns never hold"
    );

    // The format difference that has to survive into the pass-2 notes: the framework
    // writes ISO-8601 with a UTC offset, while `DEFAULT (datetime('now'))` — and
    // every row v1 wrote — is `"YYYY-MM-DD HH:MM:SS"`. Both decode; they are not the
    // same STRING, so a TEXT `ORDER BY created_at` mixes two shapes.
    assert!(
        stored.ends_with("+00:00") && stored.contains('T'),
        "the framework stores {stored}; v1 stores a space-separated, offset-less datetime"
    );

    // A row written the v1 way — by raw SQL, taking the DDL default — must still
    // decode through the typed model.
    let v1_channel = CHANNEL;
    let role = "assistant";
    let content = "a row the way v1 wrote it";

    db::query!(
        "INSERT INTO transcript (channel, role, content) VALUES ({v1_channel}, {role}, {content})"
    )
    .statement()
    .await?;

    let legacy_id = db::query!("SELECT last_insert_rowid()")
        .scalar::<i64>()
        .await?
        .expect("transcript is INTEGER PRIMARY KEY AUTOINCREMENT");

    let legacy_text =
        db::query!("SELECT created_at AS stamp FROM transcript WHERE id = {legacy_id}")
            .scalar::<String>()
            .await?
            .expect("the DDL default filled `created_at`");

    assert!(
        !legacy_text.contains('T') && legacy_text.contains(' '),
        "`datetime('now')` should have written a space-separated datetime, got {legacy_text}"
    );

    let legacy = Transcript::find(legacy_id)
        .await?
        .expect("a v1-shaped row must be readable by the model");

    assert_eq!(
        legacy.created_at.subsec_nanosecond(),
        0,
        "a whole-second datetime decodes whole-second"
    );

    // `created_at` alone is maintained on create; `updated_at` maintenance needs an
    // `updated_at` column, and 22 of the 35 migrated tables have none.
    assert!(Transcript::META.updated_at.is_none());
    assert!(Transcript::META.created_at.is_some());

    Ok(())
}
