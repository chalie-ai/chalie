use std::path::PathBuf;
use std::process::ExitCode;

use app::vault;
use laravel::db;
use laravel::time::Timestamp;

struct Report {
    passed: u32,
    failed: u32,
}

impl Report {
    fn check(&mut self, label: &str, ok: bool, detail: impl Into<String>) {
        if ok {
            self.passed += 1;
            println!("  ok   {label}");
        } else {
            self.failed += 1;
            println!("  FAIL {label} -- {}", detail.into());
        }
    }

    fn same<T: PartialEq + std::fmt::Debug>(&mut self, label: &str, got: T, want: T) {
        let ok = got == want;
        self.check(label, ok, format!("got {got:?}, want {want:?}"));
    }
}

fn main() -> ExitCode {
    let Ok(directory) = std::env::var("CHALIE_VAULT_DIR") else {
        eprintln!("set CHALIE_VAULT_DIR to a scratch directory before running this example");
        return ExitCode::FAILURE;
    };
    let scratch = PathBuf::from(&directory);
    let _ = std::fs::remove_dir_all(&scratch);
    if std::fs::create_dir_all(&scratch).is_err() {
        eprintln!("cannot create {}", scratch.display());
        return ExitCode::FAILURE;
    }

    app::testing::configure()
        .booted(move |_container| async move {
            let mut report = Report {
                passed: 0,
                failed: 0,
            };
            run(&directory, &mut report).await;
            println!();
            println!("passed: {}", report.passed);
            println!("failed: {}", report.failed);
            println!(
                "RESULT: {}",
                if report.failed == 0 { "PASS" } else { "FAIL" }
            );
            finish(report.failed, scratch);
        })
        .create()
        .run()
}

async fn run(directory: &str, report: &mut Report) {
    report.same(
        "backup dir from env",
        vault::backup_dir().display().to_string(),
        directory.to_string(),
    );
    report.check(
        "sealed at boot",
        vault::sealed(),
        "vault starts unlocked".to_string(),
    );
    report.check(
        "no fingerprint while sealed",
        vault::key_fingerprint().is_empty(),
        "leaked".to_string(),
    );
    report.check(
        "no unlocked_at while sealed",
        vault::unlocked_at().is_none(),
        "leaked".to_string(),
    );

    let before = vault::state().await;
    report.check(
        "state queries",
        before.is_ok(),
        format!("{:?}", before.as_ref().err()),
    );
    let Ok(before) = before else { return };
    report.same("state before init", before, "uninitialized".to_string());
    report.check(
        "unlock before init",
        vault::unlock("anything").await.err() == Some(vault::VaultError::NotInitialized),
        "not NotInitialized".to_string(),
    );

    let first = "horse battery staple";
    let opened = vault::initialize(first).await.expect("initialize");
    report.same(
        "initialize outcome",
        opened.outcome.clone(),
        vault::OUTCOME_UNLOCKED.to_string(),
    );
    let first_fingerprint = opened.key_fingerprint.clone().unwrap_or_default();
    report.same("fingerprint length", first_fingerprint.len(), 16);
    report.check(
        "cached fingerprint",
        vault::key_fingerprint() == first_fingerprint,
        "mismatch".to_string(),
    );
    report.check(
        "cached created_at",
        vault::unlocked_at().is_some(),
        "none".to_string(),
    );
    report.same(
        "state after init",
        vault::state().await.unwrap_or_default(),
        "unlocked".to_string(),
    );

    let status = vault::status().await.expect("status");
    report.same("status state", status.state.clone(), "unlocked".to_string());
    report.same(
        "status algorithm",
        status.kdf_algorithm.clone(),
        vault::KDF_ALGORITHM.to_string(),
    );
    report.same(
        "status iterations",
        status.kdf_iterations,
        vault::KDF_ITERATIONS,
    );
    report.same("status backups", status.backups, 1);
    report.check(
        "status created_at",
        status.created_at.is_some(),
        "none".to_string(),
    );
    report.same(
        "status fingerprint",
        status.key_fingerprint.clone().unwrap_or_default(),
        first_fingerprint.clone(),
    );

    report.same("singleton row", count_config().await, 1);
    let (salt_len, nonce_len, wrapped_len, kind) = head().await;
    report.same("stored kdf_salt", salt_len, vault::SALT_LEN);
    report.same("stored dek_nonce", nonce_len, vault::NONCE_LEN);
    report.same(
        "stored wrapped_dek",
        wrapped_len,
        vault::DEK_LEN + vault::TAG_LEN,
    );
    report.same("kdf_salt typeof", kind, "blob".to_string());

    let secret = "sk-live_AbC123__token";
    let blob = vault::encrypt_str(secret).expect("encrypt_str");
    report.same(
        "wire length",
        blob.len(),
        vault::NONCE_LEN + secret.len() + vault::TAG_LEN,
    );
    report.same(
        "decrypt_str",
        vault::decrypt_str(&blob).unwrap_or_default(),
        secret.to_string(),
    );
    let unicode = "unicode ☃ — 日本語";
    let stored = vault::encrypt(unicode.as_bytes()).expect("encrypt");
    report.same(
        "unicode decrypt",
        String::from_utf8(vault::decrypt(&stored).unwrap_or_default()).unwrap_or_default(),
        unicode.to_string(),
    );
    report.check(
        "distinct nonces",
        vault::split(&blob).expect("split a") != vault::split(&stored).expect("split b"),
        "nonce reuse".to_string(),
    );
    report.check(
        "empty plaintext",
        vault::decrypt_str(&vault::encrypt_str("").expect("empty"))
            .unwrap_or_default()
            .is_empty(),
        "not empty".to_string(),
    );

    insert_secret("llm", "grck", &blob).await;
    report.check(
        "secret round-trip",
        read_secret("llm", "grck").await.as_ref() == Some(&blob),
        "mismatch".to_string(),
    );
    report.same(
        "encrypted_value typeof",
        typeof_column(true).await,
        "blob".to_string(),
    );
    report.same(
        "nonce typeof",
        typeof_column(false).await,
        "blob".to_string(),
    );
    report.same("secrets count", count_secrets().await, 1);

    report.check("lock", vault::lock(), "vault was not unlocked".to_string());
    report.same(
        "state after lock",
        vault::state().await.unwrap_or_default(),
        "locked".to_string(),
    );
    report.check(
        "decrypt while locked",
        vault::decrypt_str(&blob).err() == Some(vault::VaultError::Locked),
        "no Locked error".to_string(),
    );
    report.check(
        "wrong password",
        vault::unlock("not the password").await.err() == Some(vault::VaultError::WrongPassword),
        "not WrongPassword".to_string(),
    );
    report.check(
        "locked after failure",
        vault::sealed(),
        "failure cached a key".to_string(),
    );
    let again = vault::unlock(first).await.expect("unlock");
    report.same(
        "unlock fingerprint",
        again.key_fingerprint.clone().unwrap_or_default(),
        first_fingerprint.clone(),
    );
    report.same(
        "decrypt after unlock",
        vault::decrypt_str(&blob).unwrap_or_default(),
        secret.to_string(),
    );

    let second = "second password!";
    let rotated = vault::initialize(second).await.expect("re-initialize");
    let second_fingerprint = rotated.key_fingerprint.clone().unwrap_or_default();
    report.check(
        "rotated fingerprint",
        second_fingerprint != first_fingerprint,
        "unchanged".to_string(),
    );
    report.check(
        "old blob after rotation",
        vault::decrypt(&blob).is_err(),
        "old ciphertext still decrypts".to_string(),
    );
    report.same("row still singleton", count_config().await, 1);

    let mut newest = rotated;
    for _ in 0..6 {
        newest = vault::initialize(second).await.expect("re-initialize");
    }
    let current = newest.key_fingerprint.clone().unwrap_or_default();
    report.check(
        "key rotated again",
        current != second_fingerprint && current.len() == 16,
        format!("{current:?}"),
    );
    report.same("pruned backups", backups(), 6);
    report.same(
        "status backups",
        vault::status().await.expect("status").backups,
        6,
    );
    let fresh = vault::encrypt_str(secret).expect("encrypt after rotation");
    report.same(
        "latest blob decrypt",
        vault::decrypt_str(&fresh).unwrap_or_default(),
        secret.to_string(),
    );

    db::query!("DELETE FROM vault_config")
        .insert()
        .await
        .expect("delete config");
    report.same(
        "state with cached key",
        vault::state().await.unwrap_or_default(),
        "unlocked".to_string(),
    );
    report.check(
        "lock before restore",
        vault::lock(),
        "vault was sealed".to_string(),
    );
    report.same(
        "state after row loss",
        vault::state().await.unwrap_or_default(),
        "uninitialized".to_string(),
    );
    let hopeless = vault::unlock_or_restore("definitely wrong")
        .await
        .expect("unrecoverable");
    report.same(
        "restore wrong password",
        hopeless.outcome.clone(),
        vault::OUTCOME_UNRECOVERABLE.to_string(),
    );
    report.same("still singleton after failure", count_config().await, 0);
    let restored = vault::unlock_or_restore(second).await.expect("restore");
    report.same(
        "restored outcome",
        restored.outcome.clone(),
        vault::OUTCOME_RESTORED.to_string(),
    );
    report.same(
        "restored fingerprint",
        restored.key_fingerprint.clone().unwrap_or_default(),
        current.clone(),
    );
    report.same("row recreated", count_config().await, 1);
    let (salt_len, nonce_len, wrapped_len, kind) = head().await;
    report.same("recreated kdf_salt", salt_len, vault::SALT_LEN);
    report.same("recreated dek_nonce", nonce_len, vault::NONCE_LEN);
    report.same(
        "recreated wrapped_dek",
        wrapped_len,
        vault::DEK_LEN + vault::TAG_LEN,
    );
    report.same("recreated typeof", kind, "blob".to_string());
    report.same(
        "state after restore",
        vault::state().await.unwrap_or_default(),
        "unlocked".to_string(),
    );
    report.same(
        "decrypt after restore",
        vault::decrypt_str(&fresh).unwrap_or_default(),
        secret.to_string(),
    );

    let wiped = vault::reset().await.expect("reset");
    report.same("reset config_removed", wiped.config_removed, true);
    report.same("reset secrets_orphaned", wiped.secrets_orphaned, 1);
    report.same("reset backups_removed", wiped.backups_removed, 6);
    report.same(
        "state after reset",
        vault::state().await.unwrap_or_default(),
        "uninitialized".to_string(),
    );
    report.same("orphaned secret kept", count_secrets().await, 1);
    report.check(
        "sealed after reset",
        vault::sealed(),
        "key material cached".to_string(),
    );
    report.same("backup dir emptied", backups(), 0);
    report.check(
        "unlock after reset",
        vault::unlock(second).await.err() == Some(vault::VaultError::NotInitialized),
        "not NotInitialized".to_string(),
    );
    report.check(
        "empty password",
        vault::initialize("").await.err().is_some(),
        "accepted an empty password".to_string(),
    );
    report.check(
        "oversized password",
        vault::unlock(&"p".repeat(4_097)).await.err().is_some(),
        "accepted an oversized password".to_string(),
    );
    report.same("no row from failures", count_config().await, 0);
}

fn finish(failed: u32, scratch: PathBuf) {
    let _ = std::fs::remove_dir_all(&scratch);
    std::process::exit(i32::from(failed > 0));
}

async fn count_config() -> i64 {
    let row: Option<(i64,)> = db::query!("SELECT COUNT(*) FROM vault_config")
        .select_one_as()
        .await
        .ok()
        .flatten();
    row.map_or(-1, |(count,)| count)
}

async fn count_secrets() -> i64 {
    let row: Option<(i64,)> = db::query!("SELECT COUNT(*) FROM vault_secrets")
        .select_one_as()
        .await
        .ok()
        .flatten();
    row.map_or(-1, |(count,)| count)
}

async fn head() -> (usize, usize, usize, String) {
    let row: Option<(i64, i64, i64, String)> = db::query!(
        "SELECT length(kdf_salt), length(dek_nonce), length(wrapped_dek), typeof(kdf_salt)
         FROM vault_config WHERE id = 1"
    )
    .select_one_as()
    .await
    .ok()
    .flatten();
    row.map_or((0, 0, 0, String::new()), |(salt, nonce, wrapped, kind)| {
        (
            usize::try_from(salt).unwrap_or(0),
            usize::try_from(nonce).unwrap_or(0),
            usize::try_from(wrapped).unwrap_or(0),
            kind,
        )
    })
}

fn backups() -> usize {
    std::fs::read_dir(vault::backup_dir())
        .map(|entries| entries.filter_map(std::io::Result::ok).count())
        .unwrap_or(0)
}

async fn insert_secret(scope: &str, scope_ref: &str, blob: &[u8]) {
    let (nonce, body) = vault::split(blob).expect("split");
    let scope = scope.to_owned();
    let scope_ref = scope_ref.to_owned();
    let nonce = nonce.to_vec();
    let body = body.to_vec();
    let now = Timestamp::now();
    db::query!(
        "INSERT INTO vault_secrets
            (scope, scope_ref, encrypted_value, nonce, migrated_from_fernet, created_at)
         VALUES ({scope}, {scope_ref}, {body}, {nonce}, 0, {now})"
    )
    .insert()
    .await
    .expect("insert secret");
}

async fn read_secret(scope: &str, scope_ref: &str) -> Option<Vec<u8>> {
    let scope = scope.to_owned();
    let scope_ref = scope_ref.to_owned();
    let row: Option<(Vec<u8>, Vec<u8>)> = db::query!(
        "SELECT encrypted_value, nonce FROM vault_secrets WHERE scope = {scope} AND scope_ref = {scope_ref}"
    )
    .select_one_as()
    .await
    .ok()
    .flatten();
    row.map(|(body, nonce)| vault::join(&nonce, &body))
}

async fn typeof_column(value: bool) -> String {
    let row: Option<(String,)> = if value {
        db::query!("SELECT typeof(encrypted_value) FROM vault_secrets LIMIT 1")
            .select_one_as()
            .await
            .ok()
            .flatten()
    } else {
        db::query!("SELECT typeof(nonce) FROM vault_secrets LIMIT 1")
            .select_one_as()
            .await
            .ok()
            .flatten()
    };
    row.map_or_else(String::new, |(kind,)| kind)
}
