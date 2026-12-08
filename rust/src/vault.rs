use std::cmp::Reverse;
use std::fs;
use std::num::NonZeroU32;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use laravel::db;
use laravel::time::Timestamp;
use ring::aead::{AES_256_GCM, Aad, LessSafeKey, Nonce, UnboundKey};
use ring::pbkdf2;
use ring::rand::{SecureRandom, SystemRandom};
use serde::Deserialize;
use zeroize::Zeroizing;

/// AES-256 key length: both the DEK and the PBKDF2 derived-key length.
pub const DEK_LEN: usize = 32;
/// `vault_config.kdf_salt` length.
pub const SALT_LEN: usize = 32;
/// GCM nonce length, prefixed to every v1 secret blob.
pub const NONCE_LEN: usize = 12;
/// GCM tag length, suffixed to every v1 ciphertext.
pub const TAG_LEN: usize = 16;
/// Value of `vault_config.kdf_algorithm`.
pub const KDF_ALGORITHM: &str = "pbkdf2_sha256";
/// Value of `vault_config.kdf_iterations` for newly initialized vaults.
pub const KDF_ITERATIONS: u32 = 600_000;
const MIN_KDF_ITERATIONS: u32 = 100_000;
const MAX_KDF_ITERATIONS: u32 = 5_000_000;
const MAX_PASSWORD_LEN: usize = 4_096;
const BACKUP_RETENTION: usize = 6;
/// Filename prefix of a v1 key-material backup in the secure directory.
pub const BACKUP_PREFIX: &str = "vault_backup_";
/// Filename suffix of a v1 key-material backup.
pub const BACKUP_SUFFIX: &str = ".json";
const SECURE_DIR_NAME: &str = "secure";
const SECURE_DIR_ENV: &str = "CHALIE_VAULT_DIR";
const FALLBACK_DATABASE: &str = "storage/app/chalie.sqlite";

pub const OUTCOME_UNLOCKED: &str = "unlocked";
pub const OUTCOME_RESTORED: &str = "restored";
pub const OUTCOME_UNRECOVERABLE: &str = "unrecoverable";

pub type Result<T> = std::result::Result<T, VaultError>;

type ConfigRow = (Vec<u8>, Vec<u8>, Vec<u8>, i64, Option<String>);
type Snapshot = (Backup, Vec<u8>, Vec<u8>, Vec<u8>);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VaultError {
    NotInitialized,
    Locked,
    WrongPassword,
    InvalidPassword(String),
    UnsupportedIterations(u32),
    AuthenticationFailed,
    InvalidKeyLength(usize),
    InvalidNonceLength(usize),
    InvalidPayload(String),
    Storage(String),
    Filesystem(String),
}

impl std::fmt::Display for VaultError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotInitialized => formatter.write_str("the vault has not been initialized"),
            Self::Locked => formatter.write_str("the vault is locked"),
            Self::WrongPassword => formatter.write_str("incorrect vault password"),
            Self::InvalidPassword(reason) => write!(formatter, "invalid password: {reason}"),
            Self::UnsupportedIterations(iterations) => {
                write!(formatter, "unsupported kdf_iterations: {iterations}")
            }
            Self::AuthenticationFailed => formatter.write_str("the AES-256-GCM tag did not verify"),
            Self::InvalidKeyLength(length) => write!(formatter, "invalid key length: {length}"),
            Self::InvalidNonceLength(length) => write!(formatter, "invalid nonce length: {length}"),
            Self::InvalidPayload(reason) => write!(formatter, "invalid payload: {reason}"),
            Self::Storage(reason) => write!(formatter, "vault storage error: {reason}"),
            Self::Filesystem(reason) => write!(formatter, "vault file error: {reason}"),
        }
    }
}

impl std::error::Error for VaultError {}

#[derive(Debug, Clone)]
pub struct VaultStatus {
    pub state: String,
    pub kdf_algorithm: String,
    pub kdf_iterations: u32,
    pub key_fingerprint: Option<String>,
    pub created_at: Option<String>,
    pub backups: usize,
    pub last_backup_at: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnlockReport {
    pub outcome: String,
    pub key_fingerprint: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResetReport {
    pub config_removed: bool,
    pub secrets_orphaned: u64,
    pub backups_removed: usize,
}

struct Unlocked {
    dek: Zeroizing<Vec<u8>>,
    fingerprint: String,
    created_at: Option<String>,
}

static CACHE: Mutex<Option<Unlocked>> = Mutex::new(None);

fn cache() -> std::sync::MutexGuard<'static, Option<Unlocked>> {
    CACHE.lock().unwrap_or_else(PoisonError::into_inner)
}

fn random<const N: usize>() -> Result<Zeroizing<[u8; N]>> {
    let mut bytes = Zeroizing::new([0u8; N]);
    SystemRandom::new()
        .fill(&mut bytes[..])
        .map_err(|_| VaultError::Storage("the system random source is unavailable".into()))?;
    Ok(bytes)
}

fn storage_path() -> PathBuf {
    let database = std::env::var(crate::config::database::DATABASE_ENV)
        .ok()
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| FALLBACK_DATABASE.to_owned());

    Path::new(&database)
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .map_or_else(|| PathBuf::from("."), Path::to_path_buf)
}

/// Directory holding the `vault_config` key-material snapshots taken on every key write.
///
/// Resolution order: `$CHALIE_VAULT_DIR`, then the directory beside the SQLite
/// file (`$CHALIE_DATABASE`, default `storage/app/chalie.sqlite`), mirroring v1's
/// `<instance data dir>/secure`. `laravel::config()` is deliberately not consulted:
/// it `Context::expect`s and panics outside a booted application.
#[must_use]
pub fn backup_dir() -> PathBuf {
    std::env::var(SECURE_DIR_ENV)
        .ok()
        .filter(|value| !value.trim().is_empty())
        .map_or_else(|| storage_path().join(SECURE_DIR_NAME), PathBuf::from)
}

#[derive(Debug, Default, Deserialize)]
struct Backup {
    kdf_salt: String,
    wrapped_dek: String,
    dek_nonce: String,
    #[serde(default)]
    kdf_algorithm: String,
    kdf_iterations: u32,
    #[serde(default)]
    created_at: String,
}

fn unhex(nibble: u8) -> Result<u8> {
    char::from(nibble)
        .to_digit(16)
        .and_then(|value| u8::try_from(value).ok())
        .ok_or_else(|| VaultError::InvalidPayload("backup key material is not hexadecimal".into()))
}

fn unhex_bytes(text: &str) -> Result<Vec<u8>> {
    if !text.len().is_multiple_of(2) {
        return Err(VaultError::InvalidPayload(
            "backup key material has an odd length".into(),
        ));
    }

    let digits = text.as_bytes();
    let mut bytes = Vec::with_capacity(digits.len() / 2);
    let (pairs, _) = digits.as_chunks::<2>();
    for pair in pairs {
        bytes.push(unhex(pair[0])? << 4 | unhex(pair[1])?);
    }
    Ok(bytes)
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Derive the 32-byte key-encrypting key with PBKDF2-HMAC-SHA256, matching v1's
/// `cryptography.hazmat.primitives.kdf.pbkdf2.PBKDF2HMAC` parameters.
///
/// # Errors
///
/// Returns [`VaultError::UnsupportedIterations`] when `iterations` is out of the
/// accepted range.
pub fn derive_kek(password: &[u8], salt: &[u8], iterations: u32) -> Result<Zeroizing<Vec<u8>>> {
    let Some(count) = NonZeroU32::new(iterations) else {
        return Err(VaultError::UnsupportedIterations(iterations));
    };
    if !(MIN_KDF_ITERATIONS..=MAX_KDF_ITERATIONS).contains(&iterations) {
        return Err(VaultError::UnsupportedIterations(iterations));
    }

    let mut kek = Zeroizing::new(vec![0u8; DEK_LEN]);
    pbkdf2::derive(pbkdf2::PBKDF2_HMAC_SHA256, count, salt, password, &mut kek);
    Ok(kek)
}

fn key(nonce: &[u8]) -> Result<Nonce> {
    Nonce::try_assume_unique_for_key(nonce).map_err(|_| VaultError::InvalidNonceLength(nonce.len()))
}

fn cipher(material: &[u8]) -> Result<LessSafeKey> {
    UnboundKey::new(&AES_256_GCM, material)
        .map(LessSafeKey::new)
        .map_err(|_| VaultError::InvalidKeyLength(material.len()))
}

/// AES-256-GCM seal with no associated data: output is `ciphertext || 16-byte tag`.
///
/// # Errors
///
/// Returns [`VaultError::InvalidKeyLength`] or [`VaultError::InvalidNonceLength`]
/// for wrong-size inputs, or [`VaultError::Storage`] if the sealing itself fails.
pub fn seal(material: &[u8], nonce: &[u8], plaintext: &[u8]) -> Result<Vec<u8>> {
    let mut blob = Vec::with_capacity(plaintext.len() + TAG_LEN);
    blob.extend_from_slice(plaintext);
    cipher(material)?
        .seal_in_place_append_tag(key(nonce)?, Aad::empty(), &mut blob)
        .map_err(|_| VaultError::Storage("AES-256-GCM sealing failed".into()))?;
    Ok(blob)
}

/// RFC 3339 rendering of a timestamp in v1's form: `+00:00` offset, exactly
/// six digits of fractional second.
#[must_use]
pub fn iso_utc(created_at: &Timestamp) -> String {
    format_created_at(created_at).1
}

/// AES-256-GCM open of a `ciphertext || tag` blob, verifying the tag.
///
/// # Errors
///
/// Returns [`VaultError::InvalidPayload`] for a short blob, [`VaultError::InvalidKeyLength`]
/// or [`VaultError::InvalidNonceLength`] for wrong-size inputs, and
/// [`VaultError::AuthenticationFailed`] when the tag does not verify.
pub fn open(material: &[u8], nonce: &[u8], blob: &[u8]) -> Result<Zeroizing<Vec<u8>>> {
    if blob.len() < TAG_LEN {
        return Err(VaultError::InvalidPayload(format!(
            "an AES-256-GCM blob must carry at least {TAG_LEN} bytes of tag"
        )));
    }

    let mut buffer = blob.to_vec();
    let opened = cipher(material)?
        .open_in_place(key(nonce)?, Aad::empty(), &mut buffer)
        .map_err(|_| VaultError::AuthenticationFailed)?;
    Ok(Zeroizing::new(opened.to_vec()))
}

/// Split a v1 blob into `(nonce, ciphertext || tag)`.
///
/// # Errors
///
/// Returns [`VaultError::InvalidPayload`] when the blob is shorter than nonce plus tag.
#[must_use]
pub fn split(blob: &[u8]) -> Option<(&[u8], &[u8])> {
    (blob.len() >= NONCE_LEN + TAG_LEN).then(|| blob.split_at(NONCE_LEN))
}

/// Concatenate a nonce and a `ciphertext || tag` blob into the v1 wire format.
#[must_use]
pub fn join(nonce: &[u8], ciphertext_tag: &[u8]) -> Vec<u8> {
    let mut blob = Vec::with_capacity(nonce.len() + ciphertext_tag.len());
    blob.extend_from_slice(nonce);
    blob.extend_from_slice(ciphertext_tag);
    blob
}

fn fingerprint(dek: &[u8]) -> String {
    let digest = ring::digest::digest(&ring::digest::SHA256, dek);
    hex(&digest.as_ref()[..8])
}

/// SHA-256 fingerprint of the cached data-encryption key: empty while sealed.
#[must_use]
pub fn key_fingerprint() -> String {
    cache()
        .as_ref()
        .map_or_else(String::new, |entry| entry.fingerprint.clone())
}

/// When the currently cached key material was created: `None` while sealed.
#[must_use]
pub fn unlocked_at() -> Option<String> {
    cache().as_ref().and_then(|entry| entry.created_at.clone())
}

/// Whether the vault holds a decrypted data-encryption key in memory.
#[must_use]
pub fn unlocked() -> bool {
    cache().is_some()
}

/// Whether the vault holds no data-encryption key.
#[must_use]
pub fn sealed() -> bool {
    !unlocked()
}

/// Compatibility shim for callers that only track a boolean.
///
/// # Errors
///
/// Returns [`VaultError::Storage`] when the `vault_config` table cannot be read.
pub async fn state() -> laravel::Result<String> {
    Ok(state_string().await?)
}

async fn state_string() -> Result<String> {
    if unlocked() {
        return Ok(OUTCOME_UNLOCKED.to_owned());
    }

    Ok(if has_config().await? {
        "locked".to_owned()
    } else {
        "uninitialized".to_owned()
    })
}

async fn has_config() -> Result<bool> {
    let count = db::query!("SELECT COUNT(*) FROM vault_config")
        .scalar::<i64>()
        .await
        .map_err(|error| VaultError::Storage(error.to_string()))?;
    Ok(count.unwrap_or_default() > 0)
}

/// Full vault state for the status endpoint: parameters, fingerprint, timestamps,
/// and how many key-material backups are on disk.
///
/// # Errors
///
/// Returns [`VaultError::Storage`] when the database cannot be read.
pub async fn status() -> Result<VaultStatus> {
    let state = state_string().await?;
    let head: Option<(Option<String>, i64)> =
        db::query!("SELECT created_at, kdf_iterations FROM vault_config WHERE id = 1")
            .select_one_as()
            .await
            .map_err(|error| VaultError::Storage(error.to_string()))?;

    let backups = list_backups();
    let (created_at, iterations) = head.map_or_else(
        || (None, KDF_ITERATIONS),
        |(created, iterations)| (created, u32::try_from(iterations).unwrap_or(KDF_ITERATIONS)),
    );
    let fingerprint = (state == OUTCOME_UNLOCKED)
        .then(key_fingerprint)
        .filter(|value| !value.is_empty());

    Ok(VaultStatus {
        state,
        kdf_algorithm: KDF_ALGORITHM.to_owned(),
        kdf_iterations: iterations,
        key_fingerprint: fingerprint,
        created_at,
        last_backup_at: backups
            .first()
            .and_then(|path| stamp_of(path).map(|stamp| stamp.to_owned())),
        backups: backups.len(),
    })
}

fn stamp_of(path: &Path) -> Option<&str> {
    let name = path.file_name()?.to_str()?;
    let stamp = name
        .strip_prefix(BACKUP_PREFIX)?
        .strip_suffix(BACKUP_SUFFIX)?;
    let head = stamp.split('_').next().unwrap_or(stamp);
    (head.len() >= 15
        && head
            .chars()
            .all(|character| character.is_ascii_digit() || character == 'T'))
    .then_some(head)
}

fn list_backups() -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(backup_dir()) else {
        return Vec::new();
    };

    let mut paths: Vec<PathBuf> = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| {
                    name.starts_with(BACKUP_PREFIX) && name.ends_with(BACKUP_SUFFIX)
                })
        })
        .collect();

    paths.sort_by_key(|path| Reverse(path.clone()));
    paths
}

fn check_password(password: &str) -> Result<()> {
    if password.is_empty() {
        return Err(VaultError::InvalidPassword("a password is required".into()));
    }
    if password.len() > MAX_PASSWORD_LEN {
        return Err(VaultError::InvalidPassword(format!(
            "a password must be at most {MAX_PASSWORD_LEN} bytes"
        )));
    }
    Ok(())
}

fn storage(error: laravel::Error) -> VaultError {
    VaultError::Storage(error.to_string())
}

async fn write_config(
    salt: &[u8],
    nonce: &[u8],
    wrapped: &[u8],
    iterations: u32,
    created_at: &Timestamp,
) -> Result<()> {
    let algorithm = KDF_ALGORITHM;
    let iterations = i64::from(iterations);
    let salt_bytes = salt;
    let nonce_bytes = nonce;
    let wrapped_bytes = wrapped;

    db::query!(
        "INSERT INTO vault_config
            (id, kdf_salt, kdf_algorithm, kdf_iterations, wrapped_dek, dek_nonce, created_at, updated_at)
         VALUES (1, {salt_bytes}, {algorithm}, {iterations}, {wrapped_bytes}, {nonce_bytes}, {created_at}, {created_at})
         ON CONFLICT(id) DO UPDATE SET
            kdf_salt = {salt_bytes},
            kdf_algorithm = {algorithm},
            kdf_iterations = {iterations},
            wrapped_dek = {wrapped_bytes},
            dek_nonce = {nonce_bytes},
            created_at = {created_at},
            updated_at = {created_at}"
    )
    .insert()
    .await
    .map_err(storage)?;

    Ok(())
}

async fn store(
    kek: &[u8],
    salt: &[u8],
    iterations: u32,
    dek: &[u8],
    created_at: &Timestamp,
) -> Result<()> {
    let nonce = random::<NONCE_LEN>()?;
    let wrapped = seal(kek, &nonce[..], dek)?;
    write_config(salt, &nonce[..], &wrapped, iterations, created_at).await
}

/// Generate a fresh DEK, wrap it with a password-derived KEK, persist the
/// singleton `vault_config` row, and cache the DEK so the vault is usable.
///
/// Overwrites any existing key material, matching v1's `initialize()`, which
/// deletes and replaces the row so re-registration always starts clean. v1 does
/// not leave the vault unlocked; this does, because the caller has just proven
/// knowledge of the password.
///
/// # Errors
///
/// Returns [`VaultError::InvalidPassword`] for an empty or oversized password,
/// [`VaultError::Storage`] for database or RNG failure, and
/// [`VaultError::Filesystem`] when the key-material backup cannot be written.
pub async fn initialize(password: &str) -> Result<UnlockReport> {
    check_password(password)?;

    let dek = random::<DEK_LEN>()?;
    let salt = random::<SALT_LEN>()?;
    let kek = derive_kek(password.as_bytes(), &salt[..], KDF_ITERATIONS)?;
    let created_at = Timestamp::now();

    store(&kek[..], &salt[..], KDF_ITERATIONS, &dek[..], &created_at).await?;
    backup(&salt[..], &kek[..], &dek[..], &created_at)?;

    let dek = Zeroizing::new(dek.to_vec());
    let marker = fingerprint(&dek[..]);
    *cache() = Some(Unlocked {
        dek,
        fingerprint: marker.clone(),
        created_at: Some(created_at.to_string()),
    });

    Ok(UnlockReport {
        outcome: OUTCOME_UNLOCKED.to_owned(),
        key_fingerprint: Some(marker),
    })
}

/// Derive the KEK from `password`, unwrap the DEK, and cache it.
///
/// # Errors
///
/// Returns [`VaultError::NotInitialized`] when `vault_config` has no row,
/// [`VaultError::WrongPassword`] when the GCM tag does not verify,
/// [`VaultError::UnsupportedIterations`] for an out-of-range iteration count,
/// and [`VaultError::Storage`] for database errors.
pub async fn unlock(password: &str) -> Result<UnlockReport> {
    check_password(password)?;
    let (salt, nonce, wrapped, iterations, created_at) = load().await?;
    let kek = derive_kek(password.as_bytes(), &salt, iterations)?;
    let dek = open(&kek[..], &nonce, &wrapped).map_err(|error| {
        if matches!(error, VaultError::AuthenticationFailed) {
            VaultError::WrongPassword
        } else {
            error
        }
    })?;
    Ok(cache_dek(dek, created_at))
}

async fn load() -> Result<(Vec<u8>, Vec<u8>, Vec<u8>, u32, Option<String>)> {
    let row: Option<ConfigRow> = db::query!(
        "SELECT kdf_salt, dek_nonce, wrapped_dek, kdf_iterations, created_at
         FROM vault_config WHERE id = 1"
    )
    .select_one_as()
    .await
    .map_err(storage)?;

    let Some((salt, nonce, wrapped, iterations, created_at)) = row else {
        return Err(VaultError::NotInitialized);
    };

    let Ok(iterations) = u32::try_from(iterations) else {
        return Err(VaultError::UnsupportedIterations(u32::MAX));
    };

    Ok((salt, nonce, wrapped, iterations, created_at))
}

fn cache_dek(dek: Zeroizing<Vec<u8>>, created_at: Option<String>) -> UnlockReport {
    let marker = fingerprint(&dek[..]);
    *cache() = Some(Unlocked {
        dek,
        fingerprint: marker.clone(),
        created_at,
    });
    UnlockReport {
        outcome: OUTCOME_UNLOCKED.to_owned(),
        key_fingerprint: Some(marker),
    }
}

/// Key-material backup body in v1's exact `json.dumps(..., indent=2)` form:
/// insertion-ordered keys, two-space indent, lowercase hex, no trailing newline.
#[must_use]
pub fn backup_payload(
    salt: &[u8],
    wrapped: &[u8],
    nonce: &[u8],
    iterations: u32,
    created_at: &str,
) -> String {
    format!(
        "{{\n  \"kdf_salt\": \"{}\",\n  \"wrapped_dek\": \"{}\",\n  \"dek_nonce\": \"{}\",\n  \"kdf_algorithm\": \"{}\",\n  \"kdf_iterations\": {},\n  \"created_at\": \"{}\"\n}}",
        hex(salt),
        hex(wrapped),
        hex(nonce),
        KDF_ALGORITHM,
        iterations,
        created_at
    )
}

fn backup(salt: &[u8], kek: &[u8], dek: &[u8], created_at: &Timestamp) -> Result<()> {
    let nonce = random::<NONCE_LEN>()?;
    let wrapped = seal(kek, &nonce[..], dek)?;
    let text = backup_payload(
        salt,
        &wrapped,
        &nonce[..],
        KDF_ITERATIONS,
        &iso_utc(created_at),
    );

    let directory = backup_dir();
    fs::create_dir_all(&directory)
        .map_err(|error| VaultError::Filesystem(format!("{}: {error}", directory.display())))?;
    set_mode(&directory, 0o700)?;

    let stamp = backup_stamp(created_at);
    let path = 'find: {
        for index in 0..=u16::MAX {
            let name = if index == 0 {
                stamp.clone()
            } else {
                format!("{stamp}_{index}")
            };
            let candidate = directory.join(format!("{BACKUP_PREFIX}{name}{BACKUP_SUFFIX}"));
            if !candidate.exists() {
                break 'find candidate;
            }
        }
        return Err(VaultError::Filesystem(format!(
            "no vault backup filename free in {}",
            directory.display()
        )));
    };

    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, &text)
        .map_err(|error| VaultError::Filesystem(format!("{}: {error}", tmp.display())))?;
    set_mode(&tmp, 0o400)?;
    fs::rename(&tmp, &path)
        .map_err(|error| VaultError::Filesystem(format!("{}: {error}", path.display())))?;
    set_mode(&path, 0o400)?;

    prune();
    Ok(())
}

/// Filesystem-safe v1 backup stamp for a timestamp: `%Y%m%dT%H%M%S%f`.
#[must_use]
pub fn backup_stamp(created_at: &Timestamp) -> String {
    let (stamp, _iso) = format_created_at(created_at);
    stamp
}

fn format_created_at(created_at: &Timestamp) -> (String, String) {
    let text = created_at.to_string();
    let cut = text
        .char_indices()
        .find(|(index, character)| *index > 10 && matches!(character, 'Z' | 'z' | '+' | '-'))
        .map_or(text.len(), |(index, _)| index);
    let head = &text[..cut];
    let (clock, fraction) = match head.split_once('.') {
        Some((clock, fraction)) => (clock, fraction),
        None => (head, ""),
    };
    let digits: String = fraction
        .chars()
        .filter(|character| character.is_ascii_digit())
        .collect();
    let mut fraction = digits.clone();
    fraction.extend(std::iter::repeat_n(
        '0',
        6_usize.saturating_sub(fraction.len()),
    ));
    fraction.truncate(6);
    let stamp: String = clock
        .chars()
        .filter(|character| character.is_ascii_alphanumeric())
        .collect();
    let iso = if digits.is_empty() {
        format!("{clock}+00:00")
    } else {
        format!("{clock}.{fraction}+00:00")
    };
    (format!("{stamp}{fraction}"), iso)
}

fn set_mode(path: &Path, mode: u32) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;

    fs::set_permissions(path, fs::Permissions::from_mode(mode))
        .map_err(|error| VaultError::Filesystem(format!("{}: {error}", path.display())))
}

fn prune() {
    for stale in list_backups().into_iter().skip(BACKUP_RETENTION) {
        let _ = fs::remove_file(stale);
    }
}

fn read_backup(path: &Path) -> Result<Snapshot> {
    let text = fs::read_to_string(path)
        .map_err(|error| VaultError::Filesystem(format!("{}: {error}", path.display())))?;
    let backup = serde_json::from_str::<Backup>(&text)
        .map_err(|error| VaultError::InvalidPayload(format!("{}: {error}", path.display())))?;
    let salt = unhex_bytes(&backup.kdf_salt)?;
    let nonce = unhex_bytes(&backup.dek_nonce)?;
    let wrapped = unhex_bytes(&backup.wrapped_dek)?;
    if !backup.kdf_algorithm.is_empty() && backup.kdf_algorithm != KDF_ALGORITHM {
        return Err(VaultError::InvalidPayload(format!(
            "{}: unsupported kdf_algorithm {}",
            path.display(),
            backup.kdf_algorithm
        )));
    }
    Ok((backup, salt, nonce, wrapped))
}

fn backup_dek(
    backup: &Backup,
    salt: &[u8],
    nonce: &[u8],
    wrapped: &[u8],
    password: &str,
) -> Result<Zeroizing<Vec<u8>>> {
    let kek = derive_kek(password.as_bytes(), salt, backup.kdf_iterations)?;
    open(&kek[..], nonce, wrapped)
}

/// Recover the data-encryption key from one v1 backup snapshot, without reading or
/// writing the database.
///
/// # Errors
///
/// Returns [`VaultError::Filesystem`] when the snapshot cannot be read,
/// [`VaultError::InvalidPayload`] for malformed key material, [`VaultError::UnsupportedIterations`]
/// for an out-of-range iteration count, and [`VaultError::AuthenticationFailed`]
/// when `password` does not unwrap the stored key.
pub fn recover_from_backup(path: &Path, password: &str) -> Result<Zeroizing<Vec<u8>>> {
    let (backup, salt, nonce, wrapped) = read_backup(path)?;
    backup_dek(&backup, &salt, &nonce, &wrapped, password)
}

/// Open the vault with `password`, falling back to the filesystem backups.
///
/// Mirrors v1: try the live row, then every retained backup newest-first, and
/// rewrite `vault_config` from the first backup that opens. `unrecoverable`
/// means the DEK is permanently lost and the caller must wipe the account.
///
/// # Errors
///
/// Returns [`VaultError::InvalidPassword`] for an empty or oversized password,
/// [`VaultError::Storage`] for database errors, and [`VaultError::Filesystem`]
/// when a recovered key cannot be persisted.
pub async fn unlock_or_restore(password: &str) -> Result<UnlockReport> {
    check_password(password)?;

    match unlock(password).await {
        Ok(report) => return Ok(report),
        Err(VaultError::WrongPassword | VaultError::NotInitialized) => {}
        Err(error) => return Err(error),
    }

    for path in list_backups() {
        let Ok((backup, salt, nonce, wrapped)) = read_backup(&path) else {
            continue;
        };
        let Ok(dek) = backup_dek(&backup, &salt, &nonce, &wrapped, password) else {
            continue;
        };

        write_config(
            &salt,
            &nonce,
            &wrapped,
            backup.kdf_iterations,
            &Timestamp::now(),
        )
        .await?;
        return Ok(UnlockReport {
            outcome: OUTCOME_RESTORED.to_owned(),
            key_fingerprint: Some(
                cache_dek(dek, Some(backup.created_at))
                    .key_fingerprint
                    .unwrap_or_default(),
            ),
        });
    }

    Ok(UnlockReport {
        outcome: OUTCOME_UNRECOVERABLE.to_owned(),
        key_fingerprint: None,
    })
}

/// Clear the cached DEK.
#[must_use]
pub fn lock() -> bool {
    cache().take().is_some()
}

/// Delete the `vault_config` row, clear the DEK, and remove every backup file.
///
/// Mirrors v1's `reset()`: called only when recovery has already failed, so the
/// backups protect nothing. `vault_secrets` rows are left in place as unreadable
/// orphans, exactly as v1 leaves them.
///
/// # Errors
///
/// Returns [`VaultError::Storage`] when the rows cannot be deleted.
pub async fn reset() -> Result<ResetReport> {
    let orphaned = db::query!("SELECT COUNT(*) FROM vault_secrets")
        .scalar::<i64>()
        .await
        .ok()
        .flatten()
        .map_or(0, |value| u64::try_from(value).unwrap_or(u64::MAX));

    let removed = db::query!("DELETE FROM vault_config WHERE id = 1")
        .delete()
        .await
        .is_ok();

    *cache() = None;

    let backups = list_backups();
    let removed_files = backups
        .into_iter()
        .filter(|path| fs::remove_file(path).is_ok())
        .count();

    Ok(ResetReport {
        config_removed: removed,
        secrets_orphaned: orphaned,
        backups_removed: removed_files,
    })
}

/// Encrypt `plaintext` with the cached DEK as `nonce || ciphertext || tag`.
///
/// # Errors
///
/// Returns [`VaultError::Locked`] when the vault is sealed, [`VaultError::Storage`]
/// when no random nonce is available, and [`VaultError::InvalidKeyLength`] if the
/// cached key is not 32 bytes.
pub fn encrypt(plaintext: &[u8]) -> Result<Vec<u8>> {
    let nonce = random::<NONCE_LEN>()?;
    let key = dek()?;
    let blob = encrypt_with(&key, &nonce[..], plaintext)?;
    Ok(join(&nonce[..], &blob))
}

fn dek() -> Result<Zeroizing<Vec<u8>>> {
    cache()
        .as_ref()
        .map(|entry| entry.dek.clone())
        .ok_or(VaultError::Locked)
}

/// Encrypt with an explicit key and nonce: `ciphertext || tag`.
///
/// # Errors
///
/// Propagates [`VaultError::InvalidKeyLength`] and [`VaultError::InvalidNonceLength`].
pub fn encrypt_with(key: &[u8], nonce: &[u8], plaintext: &[u8]) -> Result<Vec<u8>> {
    seal(key, nonce, plaintext)
}

/// Decrypt a `nonce || ciphertext || tag` blob produced by [`encrypt`].
///
/// # Errors
///
/// Returns [`VaultError::Locked`] when sealed, [`VaultError::InvalidPayload`] for a
/// short blob, and the open errors of [`open`].
pub fn decrypt(blob: &[u8]) -> Result<Vec<u8>> {
    let (nonce, ciphertext_tag) = split(blob).ok_or_else(|| {
        VaultError::InvalidPayload(format!(
            "a blob must be at least {} bytes",
            NONCE_LEN + TAG_LEN
        ))
    })?;

    let key = dek()?;
    Ok(open(&key, nonce, ciphertext_tag)?.to_vec())
}

/// Encrypt a UTF-8 string with the cached DEK.
///
/// # Errors
///
/// Same as [`encrypt`].
pub fn encrypt_str(value: &str) -> Result<Vec<u8>> {
    encrypt(value.as_bytes())
}

/// Decrypt a blob produced by [`encrypt_str`] back into a UTF-8 string.
///
/// # Errors
///
/// Same as [`decrypt`], plus [`VaultError::InvalidPayload`] when the plaintext is
/// not valid UTF-8.
pub fn decrypt_str(blob: &[u8]) -> Result<String> {
    let plaintext = decrypt(blob)?;
    String::from_utf8(plaintext).map_err(|error| {
        VaultError::InvalidPayload(format!("plaintext is not valid UTF-8: {error}"))
    })
}
