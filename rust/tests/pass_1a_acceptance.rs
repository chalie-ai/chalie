//! Pass 1A acceptance — the schema, the search companions, and the seeders.
//!
//! Pass 1A's contract is not "it compiles". It is four claims, each asserted here
//! against a real migrated database rather than argued in prose:
//!
//! 1. the initial migration reproduces 33 of `backend/schema.sql`'s 37 tables — the
//!    three bookkeeping tables decision 30 dropped and `master_account` decision 31
//!    dropped — plus the single-row `users` table decision 19 asked for;
//! 2. `vec0` and `fts5` are live on the framework's own pooled connections, and the
//!    virtual-table census is the 2 + 4 decision 20 left standing;
//! 3. a real `MATCH` and a real `k = ?` KNN work through `laravel::db`;
//! 4. the policy seeder converges a drifted row back to the seed — the behaviour
//!    `PolicyManager.apply_seed()` was physically incapable of (§12.25).
//!
//! EVERY TEST RUNS AGAINST ITS OWN IN-MEMORY DATABASE. `src/testing.rs` forces
//! `DATABASE_URL=sqlite::memory:`, so `refresh_database` gives each test a migrated
//! database with no file slot and rolls back at the end. No test here can touch
//! `storage/app/chalie.sqlite`. The one exception is
//! [`wal_and_busy_timeout_apply_to_a_file_database`], which deliberately points at a
//! file under `target/` because an in-memory database cannot carry WAL — see its own
//! comment for why that is a fact worth pinning.

// The `assert_database_*` family are extension methods on `Application`, not
// inherent methods — without the prelude they simply do not exist.
use laravel::testing::prelude::*;
use laravel::{Application, db};

/// The 34 tables the initial migration must create: the 37 in `backend/schema.sql`
/// at base `cf9fa264`, minus the three bookkeeping tables decision 18 option D
/// orphaned (`database_lineage`, `schema_migrations`, `schema_version` — removed
/// 6 Dec 2026), minus `master_account` (decision 31, "Drop it from migration. The
/// first time a user runs the rust port they must re-setup their account"), plus
/// `users`. Diffed against `schema.sql` on 5 Dec 2026 — `comm` reported zero
/// missing and exactly one extra (`users`) — before the four drops.
const EXPECTED_TABLES: &[&str] = &[
    "agents",
    "auth_sessions",
    "compactions",
    "data_graph",
    "data_graph_edges",
    "emails_sent",
    "episodes",
    "list_items",
    "lists",
    "llm_call_log",
    "mcp_client_servers",
    "memory_graph",
    "memory_map",
    "message_queue",
    "plan_tasks",
    "policy",
    "policy_blocked_log",
    "projects",
    "providers",
    "scheduled_items",
    "settings",
    "threads",
    "tool_calls",
    "tool_configs",
    "transcript",
    "transcript_files",
    "transcript_thinking",
    "turn_executions",
    "user_synthesis",
    "users",
    "vault_config",
    "vault_secrets",
    "voice_transcript",
    "wrapper_tokens",
];

/// The three virtual tables decision 20 deleted. A negative guard, because a future
/// "restore the missing tables" commit would otherwise re-add them unnoticed.
const DELETED_COMPANIONS: &[&str] = &["episodes_fts", "episodes_vec", "lists_vec"];

/// The `data_graph` row the FTS test writes.
const FTS_KIND: &str = "fact";
const FTS_KEY: &str = "chalie-pass-1a-fts-probe";
const FTS_VALUE: &str = "quokka tessellation";

/// The width of every `float[N]` lane asserted here, matching all four in the schema.
const DIMS: usize = 768;

/// A `float[768]` literal for `vec_f32`, e.g. `[1,0,0,…]`.
fn vector_text(active: &[usize]) -> String {
    let mut parts = Vec::with_capacity(DIMS);

    for index in 0..DIMS {
        parts.push(if active.contains(&index) { "1" } else { "0" });
    }

    format!("[{}]", parts.join(","))
}

#[laravel::test]
async fn sqlite_carries_fts5_and_vec0_on_the_frameworks_connections(
    _app: Application,
) -> laravel::Result<()> {
    // Proof that `crate::db::register()` reached the pool and not just a scratch
    // connection: both helpers run through `laravel::db`, i.e. the framework's pool.
    let modules = app::db::modules().await?;

    assert!(
        modules.iter().any(|module| module == "fts5"),
        "fts5 is not in module_list: {modules:?}"
    );

    assert!(
        modules.iter().any(|module| module == "vec0"),
        "vec0 is not in module_list — `sqlite3_auto_extension` did not reach the pool: \
         {modules:?}"
    );

    // Pinned, not approximate: `=0.1.9` in Cargo.toml is load-bearing because the
    // 0.1.10-alpha.4 tarball omits four C files and does not compile (§15.6).
    assert_eq!(app::db::vec_version().await?, "v0.1.9");

    Ok(())
}

#[laravel::test]
async fn the_initial_migration_creates_every_v1_table(app: Application) -> laravel::Result<()> {
    let rows = db::query!("SELECT name FROM sqlite_master WHERE type = 'table'")
        .select()
        .await?;

    let present: Vec<String> = rows
        .iter()
        .map(|row| row.try_get::<String>("name"))
        .collect::<Result<_, _>>()?;

    for expected in EXPECTED_TABLES {
        assert!(
            present.iter().any(|name| name == expected),
            "`{expected}` is missing from the migrated database"
        );
    }

    assert_eq!(
        EXPECTED_TABLES.len(),
        34,
        "the census is 37 tables from `schema.sql`, minus the three bookkeeping tables \
         decision 18 option D orphaned and minus `master_account` (decision 31), both \
         removed 6 Dec 2026, plus `users`"
    );

    for deleted in DELETED_COMPANIONS {
        assert!(
            !present.iter().any(|name| name == deleted),
            "`{deleted}` was deleted by decision 20 and must not be recreated"
        );
    }

    app.assert_database_count("policy", 0).await;

    Ok(())
}

#[laravel::test]
async fn the_virtual_table_census_is_two_fts5_and_four_vec0(
    _app: Application,
) -> laravel::Result<()> {
    // Leading `%` is not decoration. Measured 5 Dec 2026: the migration statements are
    // raw-string literals that start with a newline, so the DDL stored in
    // `sqlite_master.sql` begins with `\\nCREATE VIRTUAL TABLE …`, and a pattern
    // anchored at the start matched nothing — the first run of this test counted 0 and
    // 0. Unanchored is the shape that survives a reformat of the migration.
    let rows = db::query!(
        "SELECT name, sql FROM sqlite_master \
         WHERE type = 'table' AND sql LIKE '%CREATE VIRTUAL TABLE%'"
    )
    .select()
    .await?;

    let mut fts5 = 0;
    let mut vec0 = 0;

    for row in &rows {
        let ddl = row.try_get::<String>("sql")?;

        if ddl.contains("USING vec0") {
            vec0 += 1;
        } else if ddl.contains("fts5") {
            fts5 += 1;
        }
    }

    // Decision 20: `schema.sql` declares 3 fts5 + 6 vec0; `episodes_fts`,
    // `episodes_vec` and `lists_vec` are not ported. Shadow objects carry
    // `CREATE TABLE …`, not `CREATE VIRTUAL TABLE …`, so this counts the companions
    // themselves and not their shadows.
    assert_eq!(fts5, 2, "expected exactly 2 fts5 companions");
    assert_eq!(vec0, 4, "expected exactly 4 vec0 lanes");
    assert_eq!(rows.len(), 6);

    Ok(())
}

#[laravel::test]
async fn integrity_check_passes_and_every_companion_is_present(
    _app: Application,
) -> laravel::Result<()> {
    let verdict = db::query!("PRAGMA integrity_check")
        .scalar::<String>()
        .await?;

    assert_eq!(verdict.as_deref(), Some("ok"));

    let rows = db::query!("SELECT name FROM sqlite_master WHERE type = 'table'")
        .select()
        .await?;

    let names: Vec<String> = rows
        .iter()
        .map(|row| row.try_get::<String>("name"))
        .collect::<Result<_, _>>()?;

    // A companion that failed halfway into its creation leaves shadow objects behind
    // and no parent. This is where that wreckage shows.
    for companion in [
        "data_graph_fts",
        "memory_graph_fts",
        "data_graph_key_vec",
        "data_graph_value_vec",
        "memory_map_cues_vec",
        "scheduled_items_vec",
    ] {
        assert!(
            names.iter().any(|name| name == companion),
            "`{companion}` has no entry in sqlite_master"
        );
    }

    Ok(())
}

#[laravel::test]
async fn an_fts5_match_joins_back_to_the_source_row_by_rowid(
    app: Application,
) -> laravel::Result<()> {
    let kind = FTS_KIND;
    let key = FTS_KEY;
    let value = FTS_VALUE;

    db::query!("INSERT INTO data_graph (kind, key, value) VALUES ({kind}, {key}, {value})")
        .statement()
        .await?;

    let rowid = db::query!("SELECT last_insert_rowid()")
        .scalar::<i64>()
        .await?
        .expect("data_graph is INTEGER PRIMARY KEY AUTOINCREMENT, so a rowid exists");

    // `data_graph_fts` is external-content (`content='data_graph'`), so SQLite keeps
    // postings plus shadows and reads column text back from `data_graph` by rowid
    // (§12.19 fact 1). There are no triggers in v1 or v2 —
    // `grep -c 'CREATE TRIGGER' backend/schema.sql` is 0 — so the index entry is
    // written explicitly, the way `SearchExpanderService` does it in v1.
    db::query!(
        "INSERT INTO data_graph_fts (rowid, key, value, kind) \
         VALUES ({rowid}, {key}, {value}, {kind})"
    )
    .statement()
    .await?;

    let term = "tessellation";

    let hits = db::query!(
        "SELECT f.rowid AS rowid, g.key AS key, g.value AS value \
         FROM data_graph_fts f JOIN data_graph g ON g.rowid = f.rowid \
         WHERE data_graph_fts MATCH {term}"
    )
    .select()
    .await?;

    assert_eq!(hits.len(), 1, "expected exactly one MATCH hit");

    let hit = &hits[0];

    assert_eq!(hit.try_get::<i64>("rowid")?, rowid);
    assert_eq!(hit.try_get::<String>("key")?, FTS_KEY);
    assert_eq!(hit.try_get::<String>("value")?, FTS_VALUE);

    // The join is the point: the text above came out of `data_graph`. If
    // `content_rowid` were wrong the join would not resolve and `value` would be NULL.
    app.assert_database_has("data_graph", serde_json::json!({ "id": rowid }))
        .await;

    Ok(())
}

#[laravel::test]
async fn vec0_runs_a_knn_and_enforces_its_own_guardrails(_app: Application) -> laravel::Result<()> {
    // Three points on a plane, so the L2 distances from the query vector are 0, 1 and
    // sqrt(2) — hand-checkable, and vec0's default metric for `float[N]` is L2.
    for (rowid, active) in [(1_i64, vec![0]), (2, vec![1]), (3, vec![0, 1])] {
        let text = vector_text(&active);

        db::query!(
            "INSERT INTO data_graph_key_vec (rowid, embedding) VALUES ({rowid}, vec_f32({text}))"
        )
        .statement()
        .await?;
    }

    let query_text = vector_text(&[0]);

    let hits = db::query!(
        "SELECT rowid, distance FROM data_graph_key_vec \
         WHERE embedding MATCH vec_f32({query_text}) AND k = 3 ORDER BY distance"
    )
    .select()
    .await?;

    assert_eq!(hits.len(), 3, "k = 3 over three vectors");

    // The error type is spelled out because the `?` inside the closure and the
    // closure's return type are mutually recursive — inference cannot break the knot.
    let ranked = hits
        .iter()
        .map(|row| {
            Ok((
                row.try_get::<i64>("rowid")?,
                row.try_get::<f64>("distance")?,
            ))
        })
        .collect::<Result<Vec<(i64, f64)>, laravel::Error>>()?;

    assert_eq!(ranked[0].0, 1, "the identical vector must rank first");
    assert_eq!(ranked[0].1, 0.0);
    assert_eq!(ranked[1].0, 3, "the diagonal point is distance 1");
    assert!(
        (ranked[1].1 - 1.0).abs() < 1e-5,
        "expected L2 1.0, got {:?}",
        ranked[1].1
    );
    assert_eq!(ranked[2].0, 2, "the orthogonal point is distance sqrt(2)");
    assert!(
        (ranked[2].1 - std::f64::consts::SQRT_2).abs() < 1e-5,
        "expected L2 sqrt(2), got {:?}",
        ranked[2].1
    );

    // Guardrail 1: vec0 refuses an unbounded KNN instead of scanning the lane. In v1
    // that shape is a Python-side bug; here it is a hard error, so it becomes a test.
    let unbounded = db::query!(
        "SELECT rowid FROM data_graph_key_vec WHERE embedding MATCH vec_f32({query_text})"
    )
    .select()
    .await;

    let unbounded = unbounded.expect_err("vec0 must require `k = ?` or a LIMIT");

    assert!(
        unbounded.to_string().contains("k = ?") || unbounded.to_string().contains("LIMIT"),
        "unexpected guardrail message: {unbounded}"
    );

    // Guardrail 2: three dimensions against a `float[768]` lane is refused, not
    // silently zero-padded.
    let wrong_dims = db::query!(
        "SELECT rowid FROM data_graph_key_vec \
         WHERE embedding MATCH vec_f32('[1,2,3]') AND k = 1"
    )
    .select()
    .await;

    let wrong_dims = wrong_dims.expect_err("vec0 must refuse a dimension mismatch");

    assert!(
        wrong_dims.to_string().to_lowercase().contains("dimension"),
        "unexpected guardrail message: {wrong_dims}"
    );

    Ok(())
}

#[laravel::test]
async fn the_policy_seeder_pulls_a_drifted_row_back_to_the_seed(
    app: Application,
) -> laravel::Result<()> {
    let first = app::seeders::policy::apply().await?;

    assert_eq!(first.seeded, 249, "the seed asset names 249 triples");
    assert_eq!(
        first.inserted, 249,
        "an empty table gets every triple inserted"
    );
    assert_eq!(
        first.retightened, 0,
        "nothing to re-tighten on a fresh table"
    );

    app.assert_database_count("policy", 249).await;

    // Reproduce the exact live drift §12.25 measured on this machine: `bash.compound`
    // is a seeded `deny` and is live `allow`, because `apply_seed()`'s
    // INSERT-OR-IGNORE could never revisit the row.
    let channel = "external_agent";
    let permission = "bash.compound";

    db::query!(
        "UPDATE policy SET setting = 'allow' \
         WHERE channel = {channel} AND permission = {permission}"
    )
    .statement()
    .await?;

    app.assert_database_has(
        "policy",
        serde_json::json!({
            "channel": "external_agent",
            "permission": "bash.compound",
            "setting": "allow"
        }),
    )
    .await;

    let second = app::seeders::policy::apply().await?;

    assert_eq!(second.inserted, 0, "no new rows on a second run");
    assert_eq!(
        second.retightened, 1,
        "the drifted row must be counted as re-tightened — `apply_seed()` could only report 0"
    );

    app.assert_database_has(
        "policy",
        serde_json::json!({
            "channel": "external_agent",
            "permission": "bash.compound",
            "setting": "deny"
        }),
    )
    .await;

    // The version stamp is what makes drift visible at all: v1 had no way to state
    // which seed a database had converged to, which is why the drift stayed hidden.
    app.assert_database_has(
        "settings",
        serde_json::json!({
            "key": app::seeders::policy::POLICY_SEED_VERSION_KEY,
            "value": app::seeders::policy::POLICY_SEED_VERSION
        }),
    )
    .await;

    Ok(())
}

#[laravel::test]
async fn seeding_twice_changes_nothing(_app: Application) -> laravel::Result<()> {
    let first = app::seeders::policy::apply().await?;
    let second = app::seeders::policy::apply().await?;

    assert_eq!(first.seeded, second.seeded, "same seed size every pass");
    assert_eq!(
        first.retightened, second.retightened,
        "nothing to re-tighten"
    );
    assert_eq!(second.unseeded, 0, "an unseeded row would be reported");

    let settings_first = app::seeders::settings::apply().await?;
    let settings_second = app::seeders::settings::apply().await?;

    assert_eq!(
        settings_first.seeded, settings_second.seeded,
        "the settings seeder reports the same seed size every run"
    );

    let total = db::query!("SELECT COUNT(*) FROM policy")
        .scalar::<i64>()
        .await?;

    assert_eq!(
        total,
        Some(249),
        "two passes must not duplicate or drop rows"
    );

    Ok(())
}

/// The one test that is not in memory, on purpose.
///
/// `src/config/database.rs` puts `journal_mode=wal&busy_timeout=5000` on the
/// connection URL, and §12.27 pins WAL as the shape the live v1 file already runs
/// with. An in-memory database cannot carry WAL, so every other test in this crate is
/// blind to that wiring. This test points the same config at a file under `target/`
/// and reads the pragmas back, so a regression in the URL is a failing test rather
/// than a production surprise.
fn app_on_a_file_database() -> Application {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/target/pass-1a-pragmas.sqlite");

    // `app::configure()`, NOT `app::testing::configure()`. The latter carries
    // `refresh_database()`, and with `DATABASE_URL` repointed at a FILE that mechanism
    // tried to stage the migrated template — 2 fts5 + 4 vec0 plus their shadow objects
    // — into it, and died at boot with
    // `no such table: data_graph_key_vec_vector_chunks00`.
    //
    // That is a finding, not a test artefact, and it is logged in the plan: in 0.2.0
    // `refresh_database` is only sound against an in-memory SQLite URL. This test needs
    // no tables at all, so it skips that machinery — the pragmas are a property of the
    // connection, not of the schema.
    app::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_env(
            "DATABASE_URL",
            format!("sqlite://{path}?mode=rwc&journal_mode=wal&busy_timeout=5000"),
        )
        .with_env("CHALIE_DATABASE", path)
        .create()
}

#[laravel::test(app = app_on_a_file_database)]
async fn wal_and_busy_timeout_apply_to_a_file_database(_app: Application) -> laravel::Result<()> {
    let journal = db::query!("PRAGMA journal_mode").scalar::<String>().await?;

    assert_eq!(
        journal.as_deref(),
        Some("wal"),
        "the connection URL's journal_mode did not reach the connection"
    );

    let timeout = db::query!("PRAGMA busy_timeout").scalar::<i64>().await?;

    assert_eq!(
        timeout,
        Some(5000),
        "busy_timeout did not reach the connection"
    );

    Ok(())
}
