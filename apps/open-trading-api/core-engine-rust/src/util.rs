//! Small shared helpers.
//!
//! KST "today" date — consolidated from byte-identical per-module copies
//! (removed PostgreSQL candle-cache helper, main::ls_kst_today,
//! investor_flow_store::today_kst, candle_store::today_kst). KST is a fixed
//! +09:00 offset (no DST), so `Utc::now().with_timezone(+09:00).date_naive()`
//! and `(Utc::now() + 9h).date_naive()` are equivalent for every instant.
//! (UTC를 그대로 쓰면 KST 자정~09시 사이에 전일로 밀려 당일 데이터가 빠진다.)
//!
//! `kst_offset`은 이 고정 KST 존 생성만 맡는다. 미장 ET는 IANA
//! `America/New_York`와 DST가 필요한 별도 계약(`crate::us_session`)이므로 이
//! 헬퍼에 존 이름이나 임의 오프셋을 받게 합치지 않는다.

use std::fs::{File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::fd::AsRawFd;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use anyhow::{Context, Result};
use chrono::{DateTime, Duration, FixedOffset, NaiveDate, TimeZone, Utc};
use hmac::{Hmac, Mac};
use serde_json::Value;
use sha2::{Digest, Sha256};

/// KST fixed offset (+09:00) in seconds.
pub const KST_OFFSET_SECS: i64 = 9 * 3600;

/// KST fixed offset (+09:00).
pub fn kst_offset() -> FixedOffset {
    FixedOffset::east_opt(KST_OFFSET_SECS as i32).expect("KST fixed offset must be valid")
}

/// Today's calendar date in KST (fixed +09:00).
pub fn today_kst_date() -> NaiveDate {
    let kst = kst_offset();
    Utc::now().with_timezone(&kst).date_naive()
}

/// 지금(KST, 고정 +09:00)의 벽시계 시각. 날짜뿐 아니라 **시각**으로 판정해야 하는
/// 곳(정산 시각 경과 여부, 세션 창 안인가)이 같은 한 지점을 쓰게 한다.
#[cfg(test)]
pub fn now_kst_naive() -> chrono::NaiveDateTime {
    let kst = kst_offset();
    Utc::now().with_timezone(&kst).naive_local()
}

/// Today's KST date formatted as `YYYYMMDD`.
pub fn today_kst_yyyymmdd() -> String {
    today_kst_date().format("%Y%m%d").to_string()
}

/// Parse a `%Y-%m-%d` or `%Y%m%d` calendar date (trimmed).
pub fn parse_ymd_flexible(raw: &str) -> Option<NaiveDate> {
    let raw = raw.trim();
    NaiveDate::parse_from_str(raw, "%Y-%m-%d")
        .or_else(|_| NaiveDate::parse_from_str(raw, "%Y%m%d"))
        .ok()
}

/// Local wall-clock time `date` + `seconds` in `tz` as a UTC epoch second.
/// Returns `None` on invalid/ambiguous/nonexistent local times.
pub fn local_epoch(
    date: NaiveDate,
    seconds: u32,
    tz: chrono_tz::Tz,
) -> Option<i64> {
    let wall = date
        .and_hms_opt(0, 0, 0)?
        .checked_add_signed(Duration::seconds(i64::from(seconds)))?;
    tz.from_local_datetime(&wall).single().map(|at| at.timestamp())
}

/// UTC epoch second formatted as RFC3339 (empty on out-of-range input).
pub fn epoch_to_rfc3339(ts: i64) -> String {
    DateTime::from_timestamp(ts, 0)
        .map(|value| value.to_rfc3339())
        .unwrap_or_default()
}

/// Current UTC time as RFC3339 with millisecond precision and `Z` suffix.
pub fn now_rfc3339_millis() -> String {
    Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

/// Parse a strict 24-hour `"HH:MM"` timestamp into `(hour, minute)`.
pub fn parse_hhmm_tuple(raw: &str) -> Option<(u32, u32)> {
    let (hour, minute) = raw.trim().split_once(':')?;
    let hour: u32 = hour.trim().parse().ok()?;
    let minute: u32 = minute.trim().parse().ok()?;
    (hour < 24 && minute < 60).then_some((hour, minute))
}

/// Validate a single path component against traversal and separator injection.
/// Mirrors the historical reader rule: non-empty, no `..`, only
/// ASCII alphanumerics plus `-`, `_`, `@`, `.`.
pub fn safe_path_component(raw: &str) -> Option<&str> {
    let value = raw.trim();
    if value.is_empty()
        || value.contains("..")
        || !value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'@' | b'.'))
    {
        return None;
    }
    Some(value)
}

/// Bounded cache insertion helper: preserves the historical clear-when-full
/// policy shared by the HTTP summary/list/update summary projections.
pub struct LruCacheStore;

impl LruCacheStore {
    pub fn insert_bounded<K: std::hash::Hash + Eq, V>(
        cache: &mut std::collections::HashMap<K, V>,
        capacity: usize,
        key: K,
        value: V,
    ) {
        if cache.len() >= capacity && !cache.contains_key(&key) {
            cache.clear();
        }
        cache.insert(key, value);
    }
}

/// Exponential backoff with deterministic jitter percent in
/// `[100 - jitter_pct, 100 + jitter_pct]`.
pub fn exponential_jitter_delay(
    attempt: u32,
    base_ms: u64,
    max_ms: u64,
    jitter_pct: u64,
) -> std::time::Duration {
    let exponent = attempt.saturating_sub(1).min(5);
    let base_ms = base_ms
        .saturating_mul(1u64 << exponent)
        .min(max_ms);
    let spread = jitter_pct.saturating_mul(2).saturating_add(1);
    let jitter_percent = 100u64
        .saturating_sub(jitter_pct)
        .saturating_add((u64::from(attempt) * 17) % spread);
    std::time::Duration::from_millis(base_ms.saturating_mul(jitter_percent) / 100)
}


/// Wall-clock wait until the next KST `hh:mm:00` (today if still ahead,
/// otherwise tomorrow). Falls back to 1h when the interval doesn't convert.
/// Consolidated from the byte-identical scheduler blocks in
/// candle_store::spawn_daily_updater / investor_flow_store::spawn_daily_updater.
/// `hh`/`mm` must be a valid time of day (guaranteed by the callers' parse_hhmm).
pub fn wait_until_next_kst_hhmm(hh: u32, mm: u32) -> std::time::Duration {
    let kst = kst_offset();
    let now = Utc::now().with_timezone(&kst);
    let mut next = now
        .date_naive()
        .and_hms_opt(hh, mm, 0)
        .unwrap()
        .and_local_timezone(kst)
        .unwrap();
    if next <= now {
        next += Duration::days(1);
    }
    (next - now)
        .to_std()
        .unwrap_or(std::time::Duration::from_secs(3600))
}

/// SHA-256 digest encoded as lowercase 64-character hex.
pub fn sha256_hex(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

/// 64-character SHA-256 hex (either case).
pub fn is_valid_sha256_hex(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

/// 64-character SHA-256 hex restricted to lowercase (the encoder's output form).
pub fn is_valid_lowercase_sha256_hex(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

/// HMAC-SHA256 digest encoded as lowercase hex.
pub fn hmac_sha256_hex(key: &[u8], message: &[u8]) -> String {
    let mut mac =
        Hmac::<Sha256>::new_from_slice(key).expect("HMAC-SHA256 accepts keys of any length");
    mac.update(message);
    hex::encode(mac.finalize().into_bytes())
}

/// JSON scalar to `f64` using the shared runtime coercion rules.
pub fn value_as_f64(value: &Value) -> Option<f64> {
    match value {
        Value::Number(number) => number.as_f64(),
        Value::String(text) => text.parse::<f64>().ok(),
        Value::Bool(flag) => Some(if *flag { 1.0 } else { 0.0 }),
        _ => None,
    }
}

fn env_parse<T: std::str::FromStr>(key: &str, default: T) -> T {
    std::env::var(key)
        .ok()
        .and_then(|value| value.trim().parse().ok())
        .unwrap_or(default)
}

/// Parse a boolean environment flag (`1/true/yes/on` and `0/false/no/off`).
pub fn env_bool(key: &str, default: bool) -> bool {
    match std::env::var(key) {
        Ok(value) => match value.trim().to_ascii_lowercase().as_str() {
            "1" | "true" | "yes" | "on" => true,
            "0" | "false" | "no" | "off" => false,
            _ => default,
        },
        Err(_) => default,
    }
}

/// Parse a `u32` environment variable, falling back to `default`.
pub fn env_u32(key: &str, default: u32) -> u32 {
    env_parse(key, default)
}

/// Parse a `u64` environment variable, falling back to `default`.
pub fn env_u64(key: &str, default: u64) -> u64 {
    env_parse(key, default)
}

/// Parse a `usize` environment variable, falling back to `default`.
pub fn env_usize(key: &str, default: usize) -> usize {
    env_parse(key, default)
}

/// Trimmed, non-empty environment value.
pub fn env_non_empty(key: &str) -> Option<String> {
    std::env::var(key)
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

/// RAII exclusive file lock (flock). The single `unsafe` call site for
/// `libc::flock` lives here; dropping the guard releases the lock.
#[derive(Debug)]
pub struct FileLockGuard {
    file: File,
}

impl FileLockGuard {
    /// Acquire a blocking exclusive lock, retrying on EINTR.
    pub fn lock_exclusive(file: File) -> io::Result<Self> {
        loop {
            if unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX) } == 0 {
                return Ok(Self { file });
            }
            let error = io::Error::last_os_error();
            if error.kind() != io::ErrorKind::Interrupted {
                return Err(error);
            }
        }
    }

    /// Acquire a non-blocking exclusive lock. Returns `EWOULDBLOCK` when busy.
    pub fn try_lock_exclusive(file: File) -> io::Result<Self> {
        if unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } == 0 {
            Ok(Self { file })
        } else {
            Err(io::Error::last_os_error())
        }
    }

    /// Underlying open lock file (metadata/identity checks).
    pub fn file(&self) -> &File {
        &self.file
    }
}

impl Drop for FileLockGuard {
    fn drop(&mut self) {
        unsafe {
            libc::flock(self.file.as_raw_fd(), libc::LOCK_UN);
        }
    }
}

static ATOMIC_WRITE_SEQUENCE: AtomicU64 = AtomicU64::new(0);

fn sync_parent_dir(path: &Path) -> Result<()> {
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    File::open(parent)?
        .sync_all()
        .with_context(|| format!("fsync directory {}", parent.display()))
}

fn create_parents_synced(path: &Path) -> Result<()> {
    if let Some(parent) = path.parent().filter(|parent| !parent.as_os_str().is_empty()) {
        if !parent.exists() {
            create_parents_synced(parent)?;
            std::fs::create_dir_all(parent)?;
            sync_parent_dir(parent)?;
        }
    }
    Ok(())
}

/// Core atomic writer. `mode` (Unix) pins the temporary file permissions.
pub(crate) fn write_atomic_bytes_mode(
    path: &Path,
    bytes: &[u8],
    mode: Option<u32>,
) -> Result<()> {
    create_parents_synced(path)?;
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("atomic");
    let temporary: PathBuf = parent.join(format!(
        ".{}.{}.{}.tmp",
        name,
        std::process::id(),
        ATOMIC_WRITE_SEQUENCE.fetch_add(1, Ordering::Relaxed)
    ));
    let result = (|| -> Result<()> {
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        if let Some(mode) = mode {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(mode);
        }
        let mut file = options
            .open(&temporary)
            .with_context(|| format!("create {}", temporary.display()))?;
        #[cfg(unix)]
        if let Some(mode) = mode {
            use std::os::unix::fs::PermissionsExt;
            file.set_permissions(std::fs::Permissions::from_mode(mode))
                .with_context(|| format!("chmod {}", temporary.display()))?;
        }
        file.write_all(bytes)
            .with_context(|| format!("write {}", temporary.display()))?;
        file.sync_all()
            .with_context(|| format!("fsync {}", temporary.display()))?;
        drop(file);
        std::fs::rename(&temporary, path)
            .with_context(|| format!("rename {} -> {}", temporary.display(), path.display()))?;
        sync_parent_dir(path)?;
        Ok(())
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&temporary);
    }
    result
}

/// Write `bytes` to `path` atomically and durably: unique sibling temp file,
/// fsync file, rename, fsync parent directory (creating missing parents).
pub fn write_atomic_bytes(path: &Path, bytes: &[u8]) -> Result<()> {
    write_atomic_bytes_mode(path, bytes, None)
}

/// Like [`write_atomic_bytes`], with `private == true` creating the file
/// owner-only (`0o600` on Unix) from the start.
pub fn write_atomic_bytes_with(path: &Path, bytes: &[u8], private: bool) -> Result<()> {
    #[cfg(unix)]
    let mode = private.then_some(0o600);
    #[cfg(not(unix))]
    let mode = {
        let _ = private;
        None
    };
    write_atomic_bytes_mode(path, bytes, mode)
}

/// Streaming SHA-256 `Read` wrapper shared by evidence/provenance readers.
pub struct HashingReader<R> {
    pub inner: R,
    hasher: Sha256,
    bytes: u64,
}

impl<R> HashingReader<R> {
    pub fn new(inner: R) -> Self {
        Self {
            inner,
            hasher: Sha256::new(),
            bytes: 0,
        }
    }

    /// Account bytes already read from `inner` (custom read hooks).
    pub fn record(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.bytes = self
            .bytes
            .checked_add(bytes.len() as u64)
            .ok_or_else(|| io::Error::other("parsed source length overflow"))?;
        self.hasher.update(bytes);
        Ok(())
    }

    /// Bytes read so far.
    pub fn bytes_read(&self) -> u64 {
        self.bytes
    }

    /// Current digest as lowercase hex without consuming the reader.
    pub fn digest_hex(&self) -> String {
        hex::encode(self.hasher.clone().finalize())
    }

    /// Consume the wrapper, returning `(inner, bytes_read, digest_hex)`.
    pub fn finish(self) -> (R, u64, String) {
        (self.inner, self.bytes, hex::encode(self.hasher.finalize()))
    }
}

impl<R: Read> Read for HashingReader<R> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let read = self.inner.read(buffer)?;
        self.record(&buffer[..read])?;
        Ok(read)
    }
}

/// Secret keywords shared by every provider-message redaction path.
pub const SECRET_REDACTION_KEYWORDS: [&str; 6] = [
    "authorization",
    "access_token",
    "appsecret",
    "app_secret",
    "bearer ",
    "client_secret",
];

fn compact_and_cut(raw: &str) -> (String, usize) {
    let compact = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    let lower = compact.to_ascii_lowercase();
    let cut = SECRET_REDACTION_KEYWORDS
        .iter()
        .filter_map(|needle| lower.find(needle))
        .min()
        .unwrap_or(compact.len());
    (compact, cut)
}

/// Redact provider error text up to `max_chars` characters: collapse whitespace,
/// stop at the first secret keyword (case-insensitive) and append `[REDACTED]`.
pub fn redact_provider_message_max(raw: &str, max_chars: usize) -> String {
    let (compact, cut) = compact_and_cut(raw);
    let mut safe: String = compact[..cut].chars().take(max_chars).collect();
    if cut < compact.len() {
        safe.push_str("[REDACTED]");
    }
    safe
}

/// Provider error redaction with the standard 240-character cap.
pub fn redact_provider_message(raw: &str) -> String {
    redact_provider_message_max(raw, 240)
}

/// Prefix-only secret cut (no `[REDACTED]` suffix) for persisted diagnostics.
pub fn redact_secret_prefix(raw: &str, max_chars: usize) -> String {
    let (compact, cut) = compact_and_cut(raw);
    compact[..cut].chars().take(max_chars).collect()
}

/// In-place secret value redaction (bounded length), sharing the single keyword
/// list with [`redact_provider_message`].
pub fn redact_inline_secrets(raw: &str, max_chars: usize) -> String {
    let mut text: String = raw.chars().take(max_chars).collect();
    for keyword in SECRET_REDACTION_KEYWORDS {
        let needle = keyword.trim();
        loop {
            let lower = text.to_ascii_lowercase();
            let Some(start) = lower.find(needle) else {
                break;
            };
            let mut end = start + needle.len();
            let bytes = text.as_bytes();
            while end < bytes.len()
                && matches!(bytes[end], b'=' | b':' | b' ' | b'\t' | b'\n' | b'\r')
            {
                end += 1;
            }
            if end + 7 <= bytes.len() && bytes[end..end + 7].eq_ignore_ascii_case(b"bearer ") {
                end += 7;
            }
            let rest = &text[end..];
            let value_len = rest.find(char::is_whitespace).unwrap_or(rest.len());
            end += value_len;
            if end == start + needle.len() {
                end = start + needle.len();
            }
            text.replace_range(start..end, "[REDACTED]");
        }
    }
    text
}

const SECRET_KEY_NEEDLES: [&str; 13] = [
    "token",
    "authorization",
    "appkey",
    "appsecret",
    "secret",
    "acnt",
    "accno",
    "account",
    "password",
    "apikey",
    "credential",
    "bearer",
    "cookie",
];

/// Case/separator-insensitive secret keyword match used for keys and values.
pub fn is_secret_keyword_text(text: &str) -> bool {
    let normalized: String = text
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|character| character.to_ascii_lowercase())
        .collect();
    SECRET_KEY_NEEDLES
        .iter()
        .any(|needle| normalized.contains(needle))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(label: &str) -> Self {
            static SEQUENCE: AtomicU64 = AtomicU64::new(0);
            let path = std::env::temp_dir().join(format!(
                "mtd-util-{label}-{}-{}",
                std::process::id(),
                SEQUENCE.fetch_add(1, Ordering::Relaxed)
            ));
            std::fs::create_dir_all(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn write_atomic_bytes_creates_parents_and_replaces_content() {
        let temp = TempDir::new("atomic");
        let path = temp.0.join("nested").join("data.json");
        write_atomic_bytes(&path, b"first\n").unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"first\n");
        write_atomic_bytes(&path, b"second\n").unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"second\n");
        let leftovers: Vec<_> = std::fs::read_dir(path.parent().unwrap())
            .unwrap()
            .filter_map(|entry| entry.ok())
            .filter(|entry| entry.file_name().to_string_lossy().contains(".tmp"))
            .collect();
        assert!(leftovers.is_empty());
    }

    #[test]
    fn write_atomic_bytes_with_private_sets_owner_only_mode() {
        let temp = TempDir::new("atomic-private");
        let path = temp.0.join("secret").join("state.json");
        write_atomic_bytes_with(&path, b"classified", true).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"classified");
        let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
    }

    #[test]
    fn file_lock_guard_is_exclusive_and_releases_on_drop() {
        let temp = TempDir::new("lock");
        let path = temp.0.join("owner.lock");
        std::fs::write(&path, b"").unwrap();
        let open = || OpenOptions::new().read(true).write(true).open(&path).unwrap();
        let guard = FileLockGuard::lock_exclusive(open()).unwrap();
        let error = FileLockGuard::try_lock_exclusive(open()).unwrap_err();
        assert_eq!(error.raw_os_error(), Some(libc::EWOULDBLOCK));
        drop(guard);
        let _guard = FileLockGuard::try_lock_exclusive(open()).unwrap();
    }

    #[test]
    fn redact_provider_message_masks_all_secret_keywords() {
        for keyword in [
            "authorization",
            "access_token",
            "appsecret",
            "app_secret",
            "bearer ",
            "client_secret",
        ] {
            for variant in [keyword.to_string(), keyword.to_ascii_uppercase()] {
                let raw = format!("upstream failed before {variant}value-123 and after");
                let redacted = redact_provider_message(&raw);
                assert!(!redacted.contains("value-123"), "{keyword}: {redacted}");
                assert!(redacted.ends_with("[REDACTED]"), "{keyword}: {redacted}");
                assert!(redacted.starts_with("upstream failed before "));
            }
        }
    }

    #[test]
    fn redact_provider_message_limits_length_and_passes_plain_text() {
        assert_eq!(
            redact_provider_message("plain provider timeout"),
            "plain provider timeout"
        );
        let long = "a".repeat(300);
        assert_eq!(redact_provider_message(&long).chars().count(), 240);
        let with_secret = format!("{} authorization=secret", "a".repeat(300));
        let redacted = redact_provider_message(&with_secret);
        assert!(redacted.ends_with("[REDACTED]"));
        assert!(!redacted.contains("secret"));
    }
}
