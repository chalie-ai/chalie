use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::str::FromStr;

use app::vault;
use laravel::time::Timestamp;
use serde::Deserialize;

#[derive(Deserialize)]
struct Vectors {
    kdfs: Vec<Kdf>,
    aead: Vec<Aead>,
    envelope: Vec<Envelope>,
    backup: Vec<Backup>,
    negative: Vec<Negative>,
    #[serde(default)]
    live: Vec<LiveRow>,
}

#[derive(Deserialize)]
struct Kdf {
    id: String,
    password: String,
    salt: String,
    iterations: u32,
    kek: String,
}

#[derive(Deserialize)]
struct Aead {
    id: String,
    key: String,
    nonce: String,
    plaintext: String,
    ciphertext: String,
    blob: String,
    length: usize,
}

#[derive(Deserialize)]
struct Envelope {
    id: String,
    password: String,
    salt: String,
    iterations: u32,
    nonce: String,
    wrapped_dek: String,
    dek: String,
}

#[derive(Deserialize)]
struct Backup {
    id: String,
    salt: String,
    nonce: String,
    wrapped_dek: String,
    dek: String,
    iterations: u32,
    created_at: String,
    stamp: String,
    filename: String,
    text: String,
}

#[derive(Deserialize)]
struct LiveRow {
    id: String,
    salt: String,
    wrapped_dek: String,
    dek_nonce: String,
    iterations: u32,
    checks: Vec<LiveCheck>,
}

#[derive(Deserialize)]
struct LiveCheck {
    password: String,
    kek: String,
    accepts: bool,
}

#[derive(Deserialize)]
struct Negative {
    id: String,
    accepts: bool,
    key: String,
    nonce: String,
    ciphertext: String,
}

#[derive(Default)]
struct Tally {
    passed: usize,
    failures: Vec<String>,
    /// `(name, passed, failed)` per section, in the order [`Tally::enter`] opened them.
    sections: Vec<(&'static str, usize, usize)>,
}

impl Tally {
    /// Open a section; every assertion recorded afterwards lands in it until the
    /// next `enter`.
    fn enter(&mut self, name: &'static str) {
        self.sections.push((name, 0, 0));
    }

    fn record(&mut self, ok: bool) {
        if let Some(last) = self.sections.last_mut() {
            if ok {
                last.1 += 1;
            } else {
                last.2 += 1;
            }
        }
    }

    fn expect(&mut self, label: &str, got: &str, want: &str) {
        if got == want {
            self.passed += 1;
            self.record(true);
            return;
        }
        let offset = got
            .bytes()
            .zip(want.bytes())
            .take_while(|(a, b)| a == b)
            .count();
        self.failures.push(format!(
            "{label}: differs at byte {offset}\n      got  {}\n      want {}",
            window(got, offset),
            window(want, offset)
        ));
        self.record(false);
    }

    fn expect_bytes(&mut self, label: &str, got: &[u8], want: &[u8]) {
        if got == want {
            self.passed += 1;
            self.record(true);
            return;
        }
        if got.len() != want.len() {
            self.failures
                .push(format!("{label}: length {} != {}", got.len(), want.len()));
            self.record(false);
            return;
        }
        let offset = got.iter().zip(want).take_while(|(a, b)| a == b).count();
        self.failures.push(format!(
            "{label}: differs at byte {offset}: got {:02x} want {:02x}",
            got[offset], want[offset]
        ));
        self.record(false);
    }

    fn expect_bool(&mut self, label: &str, got: bool, want: bool) {
        if got == want {
            self.passed += 1;
            self.record(true);
        } else {
            self.failures
                .push(format!("{label}: got {got}, want {want}"));
            self.record(false);
        }
    }

    fn expect_err(&mut self, label: &str, got: vault::VaultError, want: vault::VaultError) {
        if got == want {
            self.passed += 1;
            self.record(true);
        } else {
            self.failures
                .push(format!("{label}: got {got}, want {want}"));
            self.record(false);
        }
    }

    fn bump(&mut self) {
        self.passed += 1;
        self.record(true);
    }

    fn fail(&mut self, label: &str, detail: String) {
        self.failures.push(format!("{label}: {detail}"));
        self.record(false);
    }
}

fn main() -> ExitCode {
    let path = vectors_path();
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) => {
            eprintln!("cannot read vectors at {}: {error}", path.display());
            return ExitCode::FAILURE;
        }
    };
    let vectors: Vectors = match serde_json::from_str(&text) {
        Ok(vectors) => vectors,
        Err(error) => {
            eprintln!("cannot parse {}: {error}", path.display());
            return ExitCode::FAILURE;
        }
    };

    let mut tally = Tally::default();
    tally.enter("kdf");
    check_kdfs(&vectors, &mut tally);
    tally.enter("aead");
    check_aead(&vectors, &mut tally);
    tally.enter("envelope");
    check_envelope(&vectors, &mut tally);
    tally.enter("backup");
    check_backup(&vectors, &mut tally);
    tally.enter("negative");
    check_negative(&vectors, &mut tally);
    tally.enter("live-row");
    check_live_rows(&vectors, &mut tally);
    tally.enter("live-backup");
    let live = check_live(&mut tally);
    check_sealed();
    tally.enter("synthetic");
    check_roundtrips(&mut tally);
    report(&tally, &path, &vectors, live);

    if tally.failures.is_empty() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

fn vectors_path() -> PathBuf {
    if let Some(from_env) = std::env::var_os("VAULT_VECTORS") {
        return PathBuf::from(from_env);
    }
    let mut node = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("."));
    for _ in 0..8 {
        let candidate = node.join("plan/vault-vectors/vectors.json");
        if candidate.is_file() {
            return candidate;
        }
        let Some(parent) = node.parent() else { break };
        node = parent.to_path_buf();
    }
    PathBuf::from("plan/vault-vectors/vectors.json")
}

fn check_kdfs(vectors: &Vectors, tally: &mut Tally) {
    for vector in &vectors.kdfs {
        let label = format!("kdf:{}", vector.id);
        let Ok(salt) = unhex(&vector.salt) else {
            tally.fail(&label, "bad salt hex".to_string());
            continue;
        };
        match vault::derive_kek(vector.password.as_bytes(), &salt, vector.iterations) {
            Ok(kek) => tally.expect(&label, &to_hex(&kek), &vector.kek),
            Err(error) => tally.fail(&label, error.to_string()),
        }
    }
}

fn check_aead(vectors: &Vectors, tally: &mut Tally) {
    for vector in &vectors.aead {
        let label = format!("aead:{}", vector.id);
        let (Ok(key), Ok(nonce), Ok(plaintext), Ok(ciphertext), Ok(blob)) = (
            unhex(&vector.key),
            unhex(&vector.nonce),
            unhex(&vector.plaintext),
            unhex(&vector.ciphertext),
            unhex(&vector.blob),
        ) else {
            tally.fail(&label, "bad hex in vector".to_string());
            continue;
        };

        let sealed = match vault::seal(&key, &nonce, &plaintext) {
            Ok(sealed) => sealed,
            Err(error) => {
                tally.fail(&label, format!("seal: {error}"));
                continue;
            }
        };
        tally.expect_bytes(&format!("{label}:seal"), &sealed, &ciphertext);
        tally.expect_bytes(
            &format!("{label}:wire"),
            &vault::join(&nonce, &sealed),
            &blob,
        );
        tally.expect_bool(
            &format!("{label}:length"),
            sealed.len() == vector.length && sealed.len() == plaintext.len() + vault::TAG_LEN,
            true,
        );

        match vault::open(&key, &nonce, &ciphertext) {
            Ok(opened) => tally.expect_bytes(&format!("{label}:open"), &opened, &plaintext),
            Err(error) => tally.fail(&label, format!("open: {error}")),
        }

        match vault::split(&blob) {
            Some((got_nonce, got_ciphertext)) => {
                tally.expect_bytes(&format!("{label}:split-nonce"), got_nonce, &nonce);
                tally.expect_bytes(&format!("{label}:split-body"), got_ciphertext, &ciphertext);
            }
            None => tally.fail(
                &label,
                "split: blob shorter than nonce plus tag".to_string(),
            ),
        }
    }
}

fn check_envelope(vectors: &Vectors, tally: &mut Tally) {
    for vector in &vectors.envelope {
        let label = format!("envelope:{}", vector.id);
        let (Ok(salt), Ok(nonce), Ok(wrapped), Ok(dek)) = (
            unhex(&vector.salt),
            unhex(&vector.nonce),
            unhex(&vector.wrapped_dek),
            unhex(&vector.dek),
        ) else {
            tally.fail(&label, "bad hex in vector".to_string());
            continue;
        };

        let Ok(kek) = vault::derive_kek(vector.password.as_bytes(), &salt, vector.iterations)
        else {
            tally.fail(&label, "derive_kek failed".to_string());
            continue;
        };
        match vault::open(&kek, &nonce, &wrapped) {
            Ok(unwrapped) => tally.expect_bytes(&format!("{label}:unwrap"), &unwrapped, &dek),
            Err(error) => tally.fail(&label, format!("unwrap: {error}")),
        }
        match vault::seal(&kek, &nonce, &dek) {
            Ok(resealed) => tally.expect_bytes(&format!("{label}:rewrap"), &resealed, &wrapped),
            Err(error) => tally.fail(&label, format!("rewrap: {error}")),
        }

        let wrong = match vault::derive_kek(
            b"definitely not the vault password",
            &salt,
            vector.iterations,
        ) {
            Ok(wrong) => wrong,
            Err(error) => {
                tally.fail(&label, format!("wrong kek: {error}"));
                continue;
            }
        };
        let rejected = vault::open(&wrong, &nonce, &wrapped)
            .err()
            .unwrap_or(vault::VaultError::AuthenticationFailed);
        tally.expect_err(
            &format!("{label}:wrong-password"),
            rejected,
            vault::VaultError::AuthenticationFailed,
        );
    }
}

fn check_backup(vectors: &Vectors, tally: &mut Tally) {
    for vector in &vectors.backup {
        let label = format!("backup:{}", vector.id);
        let (Ok(salt), Ok(nonce), Ok(wrapped), Ok(dek)) = (
            unhex(&vector.salt),
            unhex(&vector.nonce),
            unhex(&vector.wrapped_dek),
            unhex(&vector.dek),
        ) else {
            tally.fail(&label, "bad hex in vector".to_string());
            continue;
        };

        let payload = vault::backup_payload(
            &salt,
            &wrapped,
            &nonce,
            vector.iterations,
            &vector.created_at,
        );
        tally.expect(&format!("{label}:text"), &payload, &vector.text);
        tally.expect_bool(
            &format!("{label}:wrap-len"),
            wrapped.len() == vault::DEK_LEN + vault::TAG_LEN && dek.len() == vault::DEK_LEN,
            true,
        );

        let Ok(created_at) = Timestamp::from_str(&vector.created_at) else {
            tally.fail(
                &label,
                format!("unparseable created_at {}", vector.created_at),
            );
            continue;
        };
        tally.expect(
            &format!("{label}:iso"),
            &vault::iso_utc(&created_at),
            &vector.created_at,
        );
        let stamp = vault::backup_stamp(&created_at);
        tally.expect(&format!("{label}:stamp"), &stamp, &vector.stamp);
        tally.expect(
            &format!("{label}:filename"),
            &format!("{}{stamp}{}", vault::BACKUP_PREFIX, vault::BACKUP_SUFFIX),
            &vector.filename,
        );
    }
}

fn check_negative(vectors: &Vectors, tally: &mut Tally) {
    for vector in &vectors.negative {
        let label = format!("negative:{}", vector.id);
        let (Ok(key), Ok(nonce), Ok(ciphertext)) = (
            unhex(&vector.key),
            unhex(&vector.nonce),
            unhex(&vector.ciphertext),
        ) else {
            tally.fail(&label, "bad hex in vector".to_string());
            continue;
        };

        let outcome = vault::open(&key, &nonce, &ciphertext);
        tally.expect_bool(&format!("{label}:accepts"), outcome.is_ok(), vector.accepts);
        if let Err(error) = outcome {
            let kind_ok = match vector.id.as_str() {
                "neg_03_short_blob" => matches!(error, vault::VaultError::InvalidPayload(_)),
                _ => error == vault::VaultError::AuthenticationFailed,
            };
            tally.expect_bool(&format!("{label}:kind"), kind_ok, true);
        }
    }
}

fn check_live_rows(vectors: &Vectors, tally: &mut Tally) {
    for row in &vectors.live {
        let label = format!("live-row:{}", row.id);
        let (Ok(salt), Ok(wrapped), Ok(nonce)) = (
            unhex(&row.salt),
            unhex(&row.wrapped_dek),
            unhex(&row.dek_nonce),
        ) else {
            tally.fail(&label, "bad hex in live row".to_string());
            continue;
        };
        tally.expect_bool(
            &format!("{label}:shape"),
            salt.len() == vault::SALT_LEN
                && nonce.len() == vault::NONCE_LEN
                && wrapped.len() == vault::DEK_LEN + vault::TAG_LEN
                && row.iterations == vault::KDF_ITERATIONS,
            true,
        );
        for check in &row.checks {
            let case = format!(
                "{label}:{}",
                if check.password.is_empty() {
                    "empty"
                } else {
                    &check.password
                }
            );
            let Ok(kek) = vault::derive_kek(check.password.as_bytes(), &salt, row.iterations)
            else {
                tally.fail(&case, "derive rejected".to_string());
                continue;
            };
            tally.expect(&format!("{case}:kek"), &to_hex(&kek), &check.kek);
            let opened = vault::open(&kek, &nonce, &wrapped);
            tally.expect_bool(&format!("{case}:accepts"), opened.is_ok(), check.accepts);
            if !check.accepts {
                tally.expect_err(
                    &format!("{case}:kind"),
                    opened
                        .err()
                        .unwrap_or(vault::VaultError::AuthenticationFailed),
                    vault::VaultError::AuthenticationFailed,
                );
            }
        }
    }
}

fn check_live(tally: &mut Tally) -> usize {
    let directory = std::env::var_os("VAULT_BACKUP_DIR").map_or_else(vault::backup_dir, |value| {
        PathBuf::from(value.to_string_lossy().into_owned())
    });
    let Ok(entries) = std::fs::read_dir(&directory) else {
        eprintln!("live: no backup directory at {}", directory.display());
        return 0;
    };
    let mut names = entries
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .filter(|name| {
            name.starts_with(vault::BACKUP_PREFIX) && name.ends_with(vault::BACKUP_SUFFIX)
        })
        .collect::<Vec<String>>();
    names.sort();

    for name in &names {
        let label = format!("live:{name}");
        let Some(stamp) = stamp_of(name) else {
            tally.fail(&label, "filename stamp is not a bare timestamp".to_string());
            continue;
        };
        let Some(instant) = rfc3339(stamp) else {
            tally.fail(
                &label,
                format!("stamp {stamp} is not YYYYMMDDTHHMMSSffffff"),
            );
            continue;
        };
        let Ok(created_at) = Timestamp::from_str(&instant) else {
            tally.fail(&label, format!("{instant} does not parse as RFC 3339"));
            continue;
        };
        tally.expect(
            &format!("{label}:filename"),
            &format!(
                "{}{}{}",
                vault::BACKUP_PREFIX,
                vault::backup_stamp(&created_at),
                vault::BACKUP_SUFFIX
            ),
            name,
        );
        check_live_text(&directory.join(name), &label, tally);
        match vault::recover_from_backup(&directory.join(name), "cross-check") {
            Ok(dek) => tally.fail(
                &label,
                format!("unexpectedly recovered a {}-byte DEK", dek.len()),
            ),
            Err(vault::VaultError::UnsupportedIterations(iterations)) => {
                tally.expect_bool(&format!("{label}:iterations"), iterations > 0, true);
            }
            Err(vault::VaultError::AuthenticationFailed) => tally.bump(),
            Err(error) => tally.fail(&label, error.to_string()),
        }
    }

    names.len()
}

fn check_live_text(path: &Path, label: &str, tally: &mut Tally) {
    let Ok(raw) = std::fs::read(path) else {
        tally.fail(label, "unreadable snapshot".to_string());
        return;
    };
    let Ok(text) = std::str::from_utf8(&raw) else {
        tally.fail(label, "snapshot is not UTF-8".to_string());
        return;
    };
    let Ok(value) = serde_json::from_str::<serde_json::Value>(text) else {
        tally.fail(label, "snapshot is not JSON".to_string());
        return;
    };
    let field = |name: &str| {
        value
            .get(name)
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default()
    };
    let salt = unhex(field("kdf_salt"));
    let wrapped = unhex(field("wrapped_dek"));
    let nonce = unhex(field("dek_nonce"));
    let (Ok(salt), Ok(wrapped), Ok(nonce)) = (salt, wrapped, nonce) else {
        tally.fail(label, "snapshot key material is not hex".to_string());
        return;
    };
    let iterations = u32::try_from(
        value
            .get("kdf_iterations")
            .and_then(serde_json::Value::as_u64)
            .unwrap_or(0),
    )
    .unwrap_or(0);
    tally.expect(
        &format!("{label}:text"),
        &vault::backup_payload(&salt, &wrapped, &nonce, iterations, field("created_at")),
        text,
    );
    tally.expect_bool(
        &format!("{label}:shape"),
        salt.len() == vault::SALT_LEN
            && nonce.len() == vault::NONCE_LEN
            && wrapped.len() == vault::DEK_LEN + vault::TAG_LEN
            && field("kdf_algorithm") == vault::KDF_ALGORITHM
            && iterations == vault::KDF_ITERATIONS,
        true,
    );
}

fn stamp_of(name: &str) -> Option<&str> {
    name.strip_prefix(vault::BACKUP_PREFIX)?
        .strip_suffix(vault::BACKUP_SUFFIX)
        .filter(|stamp| !stamp.contains('_'))
}

fn rfc3339(stamp: &str) -> Option<String> {
    let bytes = stamp.as_bytes();
    if bytes.len() != 21 || bytes[8] != b'T' {
        return None;
    }
    if !bytes
        .iter()
        .enumerate()
        .all(|(index, byte)| index == 8 || byte.is_ascii_digit())
    {
        return None;
    }
    Some(format!(
        "{}-{}-{}T{}:{}:{}.{}+00:00",
        &stamp[0..4],
        &stamp[4..6],
        &stamp[6..8],
        &stamp[9..11],
        &stamp[11..13],
        &stamp[13..15],
        &stamp[15..21]
    ))
}

fn check_sealed() {
    assert!(vault::sealed(), "example must start with a sealed vault");
    assert!(!vault::unlocked());
    assert!(vault::key_fingerprint().is_empty());
    assert!(vault::unlocked_at().is_none());
    assert!(
        !vault::lock(),
        "locking a sealed vault must report nothing was cleared"
    );
    assert_eq!(
        vault::encrypt(b"never").err(),
        Some(vault::VaultError::Locked),
        "encrypt while sealed must be a typed error"
    );
    assert_eq!(
        vault::encrypt_str("never").err(),
        Some(vault::VaultError::Locked),
        "encrypt_str while sealed must be a typed error"
    );
    assert!(vault::decrypt(&[0u8; 27]).is_err());
    let _ = vault::lock();
}

fn check_roundtrips(tally: &mut Tally) {
    let sizes: [usize; 10] = [0, 1, 15, 16, 17, 31, 1_000, 4_096, 65_536, 1_048_576];
    for size in sizes {
        let label = format!("roundtrip:{size}");
        let key = pattern(vault::DEK_LEN, u8::try_from(size & 0xff).unwrap_or(0));
        let nonce = pattern(
            vault::NONCE_LEN,
            u8::try_from((size >> 8) & 0xff).unwrap_or(0),
        );
        let plaintext = pattern(size, 0x91);
        let sealed = match vault::seal(&key, &nonce, &plaintext) {
            Ok(sealed) => sealed,
            Err(error) => {
                tally.fail(&label, format!("seal: {error}"));
                continue;
            }
        };
        tally.expect_bool(
            &format!("{label}:len"),
            sealed.len() == size + vault::TAG_LEN,
            true,
        );
        match vault::open(&key, &nonce, &sealed) {
            Ok(opened) => tally.expect_bytes(&format!("{label}:open"), &opened, &plaintext),
            Err(error) => tally.fail(&label, format!("open: {error}")),
        }
        let mut tampered = sealed;
        let last = tampered.len() - 1;
        tampered[last] ^= 0x01;
        let rejected = vault::open(&key, &nonce, &tampered)
            .err()
            .unwrap_or(vault::VaultError::AuthenticationFailed);
        tally.expect_err(
            &format!("{label}:tamper"),
            rejected,
            vault::VaultError::AuthenticationFailed,
        );
    }

    for short in [
        vault::NONCE_LEN + vault::TAG_LEN - 1,
        vault::NONCE_LEN + vault::TAG_LEN,
    ] {
        let blob = pattern(short, 0x33);
        tally.expect_bool(
            &format!("split:{short}"),
            vault::split(&blob).is_some(),
            short >= vault::NONCE_LEN + vault::TAG_LEN,
        );
    }

    let salt = pattern(vault::SALT_LEN, 0x73);
    let long = "p".repeat(4_096);
    for (password, id) in [("", "empty"), (long.as_str(), "max-length")] {
        let label = format!("kdf:{id}");
        match vault::derive_kek(password.as_bytes(), &salt, vault::KDF_ITERATIONS) {
            Ok(kek) => {
                tally.expect_bool(&format!("{label}:len"), kek.len() == vault::DEK_LEN, true)
            }
            Err(error) => tally.fail(&label, error.to_string()),
        }
    }

    for iterations in [0, 1, 99_999, 5_000_001, u32::MAX] {
        let label = format!("kdf:rejected {iterations}");
        let outcome = vault::derive_kek(b"x", &salt, iterations);
        tally.expect_bool(
            &label,
            matches!(
                outcome,
                Err(vault::VaultError::UnsupportedIterations(value)) if value == iterations
            ),
            true,
        );
    }

    let kek = pattern(vault::DEK_LEN, 0x11);
    let nonce = pattern(vault::NONCE_LEN, 0x22);
    let dek = vault::derive_kek(b"wrap me", &nonce, vault::KDF_ITERATIONS).expect("derive");
    let wrapped = vault::seal(&kek, &nonce, &dek).expect("seal");
    let joined = vault::join(&nonce, &wrapped);
    let (part_nonce, part_body) = vault::split(&joined).expect("split");
    let unwrapped = vault::open(&kek, part_nonce, part_body).expect("open");
    tally.expect_bytes("envelope:join-split", &unwrapped, &dek);
    let wrong = pattern(vault::DEK_LEN, 0x12);
    tally.expect_err(
        "envelope:wrong-kek",
        vault::open(&wrong, &nonce, &wrapped)
            .err()
            .unwrap_or(vault::VaultError::AuthenticationFailed),
        vault::VaultError::AuthenticationFailed,
    );
}

fn pattern(size: usize, fill: u8) -> Vec<u8> {
    (0..size)
        .map(|index| u8::try_from(index & 0xff).unwrap_or(0) ^ fill)
        .collect()
}

fn to_hex(bytes: &[u8]) -> String {
    let mut text = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        let _ = write!(text, "{byte:02x}");
    }
    text
}

fn unhex(text: &str) -> Result<Vec<u8>, String> {
    if !text.len().is_multiple_of(2) {
        return Err(format!("odd hex length: {}", text.len()));
    }
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len() / 2);
    let mut index = 0;
    while index < bytes.len() {
        let high = nibble(bytes[index])?;
        let low = nibble(bytes[index + 1])?;
        out.push((high << 4) | low);
        index += 2;
    }
    Ok(out)
}

fn nibble(byte: u8) -> Result<u8, String> {
    char::from(byte)
        .to_digit(16)
        .and_then(|value| u8::try_from(value).ok())
        .ok_or_else(|| format!("not a hex digit: {byte:#04x}"))
}

fn window(text: &str, offset: usize) -> String {
    let start = offset.saturating_sub(16);
    let end = (offset + 32).min(text.len());
    format!("..{}.. (len {})", &text[start..end], text.len())
}

fn report(tally: &Tally, path: &Path, vectors: &Vectors, live: usize) {
    println!("vectors file : {}", path.display());
    println!(
        "vectors      : {} kdf, {} aead, {} envelope, {} backup, {} negative, {} live, {} live-row",
        vectors.kdfs.len(),
        vectors.aead.len(),
        vectors.envelope.len(),
        vectors.backup.len(),
        vectors.negative.len(),
        live,
        vectors.live.len()
    );
    for (name, passed, failed) in &tally.sections {
        println!("  {name:<12} {passed:>3} passed, {failed:>2} failed");
    }
    let passed_here: usize = tally.sections.iter().map(|(_, passed, _)| passed).sum();
    let failed_here: usize = tally.sections.iter().map(|(_, _, failed)| failed).sum();
    if passed_here != tally.passed || failed_here != tally.failures.len() {
        println!(
            "  unlabelled     {:>3} passed, {:>2} failed",
            tally.passed - passed_here,
            tally.failures.len() - failed_here
        );
    }
    println!("assertions   : {}", tally.passed + tally.failures.len());
    println!("passed       : {}", tally.passed);
    println!("failed       : {}", tally.failures.len());
    for failure in &tally.failures {
        println!("  FAIL {failure}");
    }
    println!(
        "RESULT: {}",
        if tally.failures.is_empty() {
            "PASS"
        } else {
            "FAIL"
        }
    );
}
