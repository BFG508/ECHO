//! SQLite persistence.
//!
//! Every read-modify-write sequence runs in a `BEGIN IMMEDIATE` transaction, which
//! takes SQLite's single write lock before the first read. That lock is held by the
//! database file, so the guarantees below hold across connections and processes.

use std::{
    path::Path,
    time::{Duration, Instant},
};

use hmac::{Hmac, KeyInit, Mac};
use sha2::Sha256;
use sqlx::{
    ConnectOptions, FromRow, SqlitePool,
    migrate::{MigrateError, Migrator},
    sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions, SqliteSynchronous},
};
use subtle::ConstantTimeEq;
use thiserror::Error;
use tokio::time::sleep;

use crate::models::{EchoPayload, NewEcho};

static MIGRATIONS: Migrator = sqlx::migrate!("./migrations");

const BEGIN_IMMEDIATE: &str = "BEGIN IMMEDIATE";
/// Every operation writes and SQLite admits one writer, so more connections would only
/// compete for its lock. Requests queue fairly for this one instead.
const MAX_CONNECTIONS: u32 = 1;
const OPEN_RETRY_DELAY: Duration = Duration::from_millis(20);
/// Rate-limit rows older than this are of no further use.
const STALE_BUCKET_SECONDS: i64 = 86_400;

/// A persistence failure. Messages never contain bound values.
#[derive(Debug, Error)]
pub enum StoreError {
    /// The database directory could not be created.
    #[error("unable to create the database directory: {0}")]
    Directory(#[from] std::io::Error),
    /// The schema could not be brought up to date.
    #[error("database migration failed: {0}")]
    Migration(#[from] MigrateError),
    /// A statement failed.
    #[error("database error: {0}")]
    Database(#[from] sqlx::Error),
    /// The rate-limit secret is not usable as an HMAC key.
    #[error("the rate-limit secret is not a valid HMAC key")]
    Secret,
    /// The system clock is set before 1970.
    #[error("the system clock is not usable")]
    Clock,
}

/// Request classes with separate rate-limit budgets.
#[derive(Clone, Copy, Debug)]
pub enum Bucket {
    /// Echo creation.
    Create,
    /// Echo reveal.
    Reveal,
}

impl Bucket {
    /// Stored and logged name.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Create => "create",
            Self::Reveal => "reveal",
        }
    }
}

/// Outcome of a rate-limit check.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RateLimit {
    /// The request may proceed.
    Allowed,
    /// The budget is spent.
    Limited {
        /// Seconds until the window ends, at least 1.
        retry_after: i64,
    },
}

/// Rows removed by [`Store::cleanup`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Removed {
    /// Expired echoes.
    pub echoes: u64,
    /// Stale rate-limit buckets.
    pub rate_limits: u64,
}

/// Handle to the SQLite database.
#[derive(Clone)]
pub struct Store {
    pool: SqlitePool,
    identity_key: Hmac<Sha256>,
}

#[derive(FromRow)]
struct StoredEcho {
    access_token_hash: String,
    failed_reveals: i64,
    max_failed_reveals: Option<i64>,
    #[sqlx(flatten)]
    payload: EchoPayload,
}

impl Store {
    /// Opens the database, creating it if necessary, and applies pending migrations.
    pub async fn open(
        path: &Path,
        busy_timeout: Duration,
        rate_limit_secret: &str,
    ) -> Result<Self, StoreError> {
        if let Some(directory) = path.parent().filter(|path| !path.as_os_str().is_empty()) {
            create_private_dir(directory)?;
        }
        let options = SqliteConnectOptions::new()
            .filename(path)
            .create_if_missing(true)
            .busy_timeout(busy_timeout)
            .foreign_keys(true)
            .journal_mode(SqliteJournalMode::Wal)
            .synchronous(SqliteSynchronous::Normal)
            .pragma("secure_delete", "ON")
            .disable_statement_logging();
        let pool_options = SqlitePoolOptions::new()
            .max_connections(MAX_CONNECTIONS)
            .acquire_timeout(busy_timeout);
        // SQLite ignores the busy timeout while it switches a new file to WAL, so
        // processes that create the database together have to retry.
        let deadline = Instant::now() + busy_timeout;
        let pool = loop {
            match pool_options.clone().connect_with(options.clone()).await {
                Err(error) if is_busy(&error) && Instant::now() < deadline => {
                    sleep(OPEN_RETRY_DELAY).await;
                }
                result => break result?,
            }
        };

        // One outer transaction makes the upgrade atomic and serialises processes
        // that start at the same time.
        let mut tx = pool.begin_with(BEGIN_IMMEDIATE).await?;
        MIGRATIONS.run(&mut *tx).await?;
        tx.commit().await?;

        let identity_key =
            Hmac::new_from_slice(rate_limit_secret.as_bytes()).map_err(|_| StoreError::Secret)?;
        Ok(Self { pool, identity_key })
    }

    /// Stores an echo. Returns `false` if the identifier is already taken.
    pub async fn create(&self, echo: &NewEcho, now: i64) -> Result<bool, StoreError> {
        let mut tx = self.pool.begin_with(BEGIN_IMMEDIATE).await?;
        sqlx::query("DELETE FROM echoes WHERE expires_at <= ?")
            .bind(now)
            .execute(&mut *tx)
            .await?;
        let inserted = sqlx::query(
            "INSERT INTO echoes (id, ciphertext, iv, access_token_hash, burn_after_reading, \
             created_at, expires_at, max_failed_reveals) VALUES (?, ?, ?, ?, ?, ?, ?, ?) \
             ON CONFLICT (id) DO NOTHING",
        )
        .bind(&echo.id)
        .bind(&echo.ciphertext)
        .bind(&echo.iv)
        .bind(&echo.access_token_hash)
        .bind(echo.burn_after_reading)
        .bind(now)
        .bind(now.saturating_add(echo.expires_in_seconds))
        .bind(echo.max_failed_reveals)
        .execute(&mut *tx)
        .await?
        .rows_affected();
        tx.commit().await?;
        Ok(inserted == 1)
    }

    /// Returns an authorised echo, deleting it in the same transaction if it is
    /// single-use.
    ///
    /// A wrong proof counts against the echo's limit of failed reveals, if it has one,
    /// and the failure that reaches the limit deletes it.
    ///
    /// `clock` is read after the write lock is held, so time spent waiting for other
    /// writers cannot extend an echo's lifetime.
    pub async fn reveal(
        &self,
        id: &str,
        presented_hash: &str,
        clock: impl FnOnce() -> Result<i64, StoreError>,
    ) -> Result<Option<EchoPayload>, StoreError> {
        let mut tx = self.pool.begin_with(BEGIN_IMMEDIATE).await?;
        let now = clock()?;
        sqlx::query("DELETE FROM echoes WHERE expires_at <= ?")
            .bind(now)
            .execute(&mut *tx)
            .await?;
        let stored: Option<StoredEcho> = sqlx::query_as(
            "SELECT ciphertext, iv, access_token_hash, failed_reveals, max_failed_reveals, \
             burn_after_reading, created_at, expires_at FROM echoes WHERE id = ?",
        )
        .bind(id)
        .fetch_optional(&mut *tx)
        .await?;

        let Some(stored) = stored else {
            tx.commit().await?;
            return Ok(None);
        };
        let authorised: bool = stored
            .access_token_hash
            .as_bytes()
            .ct_eq(presented_hash.as_bytes())
            .into();
        if !authorised {
            if let Some(limit) = stored.max_failed_reveals {
                if stored.failed_reveals.saturating_add(1) >= limit {
                    sqlx::query("DELETE FROM echoes WHERE id = ?")
                        .bind(id)
                        .execute(&mut *tx)
                        .await?;
                } else {
                    sqlx::query(
                        "UPDATE echoes SET failed_reveals = failed_reveals + 1 WHERE id = ?",
                    )
                    .bind(id)
                    .execute(&mut *tx)
                    .await?;
                }
            }
            tx.commit().await?;
            return Ok(None);
        }

        let payload = Some(stored.payload);
        if let Some(payload) = &payload {
            if payload.burn_after_reading {
                sqlx::query("DELETE FROM echoes WHERE id = ?")
                    .bind(id)
                    .execute(&mut *tx)
                    .await?;
            } else {
                sqlx::query(
                    "UPDATE echoes SET read_count = read_count + 1, last_read_at = ? WHERE id = ?",
                )
                .bind(now)
                .bind(id)
                .execute(&mut *tx)
                .await?;
            }
        }
        // The payload leaves this function only after the deletion is committed.
        tx.commit().await?;
        Ok(payload)
    }

    /// Counts a request against a fixed-window budget.
    ///
    /// Only an HMAC of `identity` is stored.
    pub async fn consume(
        &self,
        bucket: Bucket,
        identity: &str,
        limit: i64,
        window_seconds: i64,
        now: i64,
    ) -> Result<RateLimit, StoreError> {
        let identity_hash = self.pseudonymise(identity);
        let mut tx = self.pool.begin_with(BEGIN_IMMEDIATE).await?;
        let current: Option<(i64, i64)> = sqlx::query_as(
            "SELECT window_start, request_count FROM rate_limits \
             WHERE bucket = ? AND identity_hash = ?",
        )
        .bind(bucket.name())
        .bind(&identity_hash)
        .fetch_optional(&mut *tx)
        .await?;

        let outcome = match current {
            Some((start, count)) if start.saturating_add(window_seconds) > now => {
                if count >= limit {
                    RateLimit::Limited {
                        retry_after: start.saturating_add(window_seconds).saturating_sub(now),
                    }
                } else {
                    sqlx::query(
                        "UPDATE rate_limits SET request_count = request_count + 1 \
                         WHERE bucket = ? AND identity_hash = ?",
                    )
                    .bind(bucket.name())
                    .bind(&identity_hash)
                    .execute(&mut *tx)
                    .await?;
                    RateLimit::Allowed
                }
            }
            _ => {
                sqlx::query(
                    "INSERT INTO rate_limits (bucket, identity_hash, window_start, request_count) \
                     VALUES (?, ?, ?, 1) ON CONFLICT (bucket, identity_hash) DO UPDATE SET \
                     window_start = excluded.window_start, request_count = 1",
                )
                .bind(bucket.name())
                .bind(&identity_hash)
                .bind(now)
                .execute(&mut *tx)
                .await?;
                sqlx::query("DELETE FROM rate_limits WHERE window_start < ?")
                    .bind(now.saturating_sub(STALE_BUCKET_SECONDS))
                    .execute(&mut *tx)
                    .await?;
                RateLimit::Allowed
            }
        };
        tx.commit().await?;
        Ok(outcome)
    }

    /// Removes expired echoes and stale rate-limit rows, then folds the WAL back into
    /// the database file as far as other connections permit.
    pub async fn cleanup(&self, now: i64) -> Result<Removed, StoreError> {
        let echoes = sqlx::query("DELETE FROM echoes WHERE expires_at <= ?")
            .bind(now)
            .execute(&self.pool)
            .await?
            .rows_affected();
        let rate_limits = sqlx::query("DELETE FROM rate_limits WHERE window_start < ?")
            .bind(now.saturating_sub(STALE_BUCKET_SECONDS))
            .execute(&self.pool)
            .await?
            .rows_affected();
        sqlx::query("PRAGMA wal_checkpoint(PASSIVE)")
            .execute(&self.pool)
            .await?;
        Ok(Removed {
            echoes,
            rate_limits,
        })
    }

    /// Closes all connections after outstanding work completes.
    pub async fn close(&self) {
        self.pool.close().await;
    }

    fn pseudonymise(&self, identity: &str) -> String {
        let mut mac = self.identity_key.clone();
        mac.update(identity.as_bytes());
        mac.finalize()
            .into_bytes()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect()
    }
}

/// Reports whether another connection holds a conflicting lock.
fn is_busy(error: &sqlx::Error) -> bool {
    const SQLITE_BUSY: u32 = 5;
    error
        .as_database_error()
        .and_then(|error| error.code()?.parse::<u32>().ok())
        // The low byte is the primary code; the rest adds detail.
        .is_some_and(|code| code & 0xff == SQLITE_BUSY)
}

/// Creates missing directories, private to the service account where supported.
fn create_private_dir(path: &Path) -> std::io::Result<()> {
    let mut builder = std::fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o770);
    builder.create(path)
}
