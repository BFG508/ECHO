//! Persistence, expiry, migration and concurrency on real database files.
use std::{
    fs,
    path::Path,
    str::FromStr,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use echo_server::store::{Bucket, RateLimit, Removed, Store, StoreError};
use sqlx::{AssertSqlSafe, Connection, Row, SqliteConnection, sqlite::SqliteConnectOptions};
use tokio::task::JoinSet;

use crate::support::{CIPHERTEXT, SECRET, echo, id, open, proof};

const NOW: i64 = 1_800_000_000;
const PHP_SCHEMA: &str = include_str!("../fixtures/php-1.1.2-schema.sql");

/// A connection that knows nothing about the application.
async fn raw(path: &Path) -> SqliteConnection {
    let options = SqliteConnectOptions::from_str("sqlite:")
        .unwrap()
        .filename(path)
        .create_if_missing(true);
    SqliteConnection::connect_with(&options).await.unwrap()
}

async fn count(connection: &mut SqliteConnection, table: &str) -> i64 {
    sqlx::query(AssertSqlSafe(format!("SELECT count(*) FROM {table}")))
        .fetch_one(connection)
        .await
        .unwrap()
        .get(0)
}

#[tokio::test]
async fn echo_lifecycle() {
    let directory = tempfile::tempdir().unwrap();
    let store = open(&directory.path().join("missing/parents/echo.sqlite")).await;
    let (hash, wrong) = (proof(7).1, proof(8).1);

    assert!(store.create(&echo('E', true, 300), NOW).await.unwrap());
    assert!(
        !store.create(&echo('E', true, 300), NOW).await.unwrap(),
        "duplicate id"
    );
    assert!(
        store
            .reveal(&id('E'), &wrong, || Ok(NOW + 1))
            .await
            .unwrap()
            .is_none()
    );
    let payload = store
        .reveal(&id('E'), &hash, || Ok(NOW + 2))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(payload.ciphertext, CIPHERTEXT);
    assert_eq!((payload.created_at, payload.expires_at), (NOW, NOW + 300));
    assert!(
        store
            .reveal(&id('E'), &hash, || Ok(NOW + 3))
            .await
            .unwrap()
            .is_none()
    );

    assert!(store.create(&echo('G', false, 300), NOW).await.unwrap());
    for offset in 1..=3 {
        assert!(
            store
                .reveal(&id('G'), &hash, || Ok(NOW + offset))
                .await
                .unwrap()
                .is_some()
        );
    }
}

#[tokio::test]
async fn expiry_boundary_is_exclusive() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("echo.sqlite");
    let store = open(&path).await;
    let hash = proof(7).1;
    store.create(&echo('A', false, 300), NOW).await.unwrap();
    assert!(
        store
            .reveal(&id('A'), &hash, || Ok(NOW + 299))
            .await
            .unwrap()
            .is_some()
    );
    assert!(
        store
            .reveal(&id('A'), &hash, || Ok(NOW + 300))
            .await
            .unwrap()
            .is_none()
    );
    assert_eq!(
        count(&mut raw(&path).await, "echoes").await,
        0,
        "expired row is deleted"
    );

    // An expired identifier can be used again.
    assert!(store.create(&echo('B', true, 300), NOW).await.unwrap());
    assert!(
        store
            .create(&echo('B', true, 300), NOW + 300)
            .await
            .unwrap()
    );
}

#[tokio::test]
async fn cleanup_reports_removed_rows() {
    let directory = tempfile::tempdir().unwrap();
    let store = open(&directory.path().join("echo.sqlite")).await;
    store.create(&echo('A', true, 300), NOW).await.unwrap();
    store.create(&echo('B', true, 3600), NOW).await.unwrap();
    store
        .consume(Bucket::Create, "192.0.2.1", 5, 60, NOW)
        .await
        .unwrap();
    assert_eq!(
        store.cleanup(NOW + 300).await.unwrap(),
        Removed {
            echoes: 1,
            rate_limits: 0
        }
    );
    assert_eq!(
        store.cleanup(NOW + 86_401).await.unwrap(),
        Removed {
            echoes: 1,
            rate_limits: 1
        }
    );
}

#[tokio::test]
async fn rate_limit_window_and_pseudonymisation() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("echo.sqlite");
    let store = open(&path).await;
    let consume = |now| store.consume(Bucket::Reveal, "127.0.0.1", 2, 60, now);
    assert_eq!(consume(NOW).await.unwrap(), RateLimit::Allowed);
    assert_eq!(consume(NOW + 1).await.unwrap(), RateLimit::Allowed);
    assert_eq!(
        consume(NOW + 2).await.unwrap(),
        RateLimit::Limited { retry_after: 58 }
    );
    assert_eq!(
        consume(NOW + 59).await.unwrap(),
        RateLimit::Limited { retry_after: 1 }
    );
    assert_eq!(
        consume(NOW + 60).await.unwrap(),
        RateLimit::Allowed,
        "new window"
    );

    let stored: String = sqlx::query("SELECT identity_hash FROM rate_limits")
        .fetch_one(&mut raw(&path).await)
        .await
        .unwrap()
        .get(0);
    // Computed with PHP's hash_hmac, so existing buckets stay valid.
    assert_eq!(
        stored,
        "95c8170f77d40e04c156dc916fb983facc16dfb5a1e1e2443b8f57b774166f4c"
    );
}

/// One reveal out of many succeeds, across separate connection pools and rounds.
#[tokio::test(flavor = "multi_thread", worker_threads = 8)]
async fn race_single_use_echo_is_revealed_once() {
    const ROUNDS: i64 = 20;
    const CONTENDERS: usize = 64;
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("echo.sqlite");
    let stores = [open(&path).await, open(&path).await];

    for round in 0..ROUNDS {
        let now = NOW + round;
        assert!(stores[0].create(&echo('R', true, 300), now).await.unwrap());
        let barrier = Arc::new(tokio::sync::Barrier::new(CONTENDERS));
        let mut contenders = JoinSet::new();
        for index in 0..CONTENDERS {
            let store = stores[index % 2].clone();
            let barrier = Arc::clone(&barrier);
            contenders.spawn(async move {
                barrier.wait().await;
                store
                    .reveal(&id('R'), &proof(7).1, || Ok(now))
                    .await
                    .unwrap()
                    .is_some()
            });
        }
        let successes = contenders
            .join_all()
            .await
            .into_iter()
            .filter(|won| *won)
            .count();
        assert_eq!(successes, 1, "round {round}");
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 8)]
async fn race_counters_and_creations_are_exact() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("echo.sqlite");
    let stores = [open(&path).await, open(&path).await];
    assert!(stores[0].create(&echo('A', false, 300), NOW).await.unwrap());

    let mut tasks = JoinSet::new();
    for index in 0..60 {
        let store = stores[index % 2].clone();
        tasks.spawn(async move {
            let limit = store
                .consume(Bucket::Create, "192.0.2.1", 10, 60, NOW)
                .await
                .unwrap();
            let created = store.create(&echo('C', true, 300), NOW).await.unwrap();
            let read = store
                .reveal(&id('A'), &proof(7).1, || Ok(NOW))
                .await
                .unwrap();
            (limit == RateLimit::Allowed, created, read.is_some())
        });
    }
    let results = tasks.join_all().await;
    assert_eq!(
        results.iter().filter(|result| result.0).count(),
        10,
        "rate limit"
    );
    assert_eq!(
        results.iter().filter(|result| result.1).count(),
        1,
        "same id"
    );
    assert!(results.iter().all(|result| result.2), "reusable echo");

    let reads: i64 = sqlx::query("SELECT read_count FROM echoes WHERE id = ?")
        .bind(id('A'))
        .fetch_one(&mut raw(&path).await)
        .await
        .unwrap()
        .get(0);
    assert_eq!(reads, 60, "no lost updates");
}

#[test]
fn race_first_start_is_safe() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("echo.sqlite");
    std::thread::scope(|scope| {
        for _ in 0..8 {
            scope.spawn(|| {
                let runtime = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .unwrap();
                runtime.block_on(open(&path));
            });
        }
    });
}

#[tokio::test]
async fn waiting_for_the_lock_cannot_extend_a_lifetime() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("echo.sqlite");
    let store = open(&path).await;
    store.create(&echo('A', true, 300), NOW).await.unwrap();
    let mut writer = raw(&path).await;
    let lock = writer.begin_with("BEGIN IMMEDIATE").await.unwrap();

    let clock_read = Arc::new(AtomicBool::new(false));
    let seen = Arc::clone(&clock_read);
    let reveal = tokio::spawn(async move {
        store
            .reveal(&id('A'), &proof(7).1, move || {
                seen.store(true, Ordering::SeqCst);
                Ok(NOW + 300)
            })
            .await
    });
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(
        !clock_read.load(Ordering::SeqCst),
        "clock was read before the lock was held"
    );
    lock.rollback().await.unwrap();
    assert!(reveal.await.unwrap().unwrap().is_none());
}

#[tokio::test]
async fn lock_contention_fails_in_bounded_time_and_recovers() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("echo.sqlite");
    // Opening the pool also uses this timeout, including the first WAL setup on Windows.
    let store = Store::open(&path, Duration::from_secs(1), SECRET)
        .await
        .unwrap();
    store.create(&echo('A', true, 300), NOW).await.unwrap();
    let mut writer = raw(&path).await;
    let lock = writer.begin_with("BEGIN IMMEDIATE").await.unwrap();

    let started = Instant::now();
    let blocked = store.reveal(&id('A'), &proof(7).1, || Ok(NOW)).await;
    assert!(matches!(blocked, Err(StoreError::Database(_))));
    assert!(started.elapsed() < Duration::from_secs(3));
    lock.rollback().await.unwrap();
    assert!(
        store
            .reveal(&id('A'), &proof(7).1, || Ok(NOW))
            .await
            .unwrap()
            .is_some()
    );
}

#[tokio::test]
async fn php_database_is_adopted_in_place() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("echo.sqlite");
    let mut php = raw(&path).await;
    sqlx::raw_sql(PHP_SCHEMA).execute(&mut php).await.unwrap();
    for (letter, burn) in [('P', true), ('Q', false)] {
        php_insert(&mut php, letter, burn).await;
    }
    let before = columns(&mut php).await;
    php.close().await.unwrap();

    // Opening twice shows that the upgrade is idempotent.
    open(&path).await.close().await;
    let store = open(&path).await;
    for letter in ['P', 'Q'] {
        assert!(
            store
                .reveal(&id(letter), &proof(7).1, || Ok(NOW + 1))
                .await
                .unwrap()
                .is_some()
        );
    }
    store.close().await;

    // Rollback: PHP finds its columns as it left them, followed only by the two that
    // 2.1.0 added with defaults, so its schema script and its statements still work.
    let mut php = raw(&path).await;
    let mut expected = before;
    expected.extend(["max_failed_reveals".to_owned(), "failed_reveals".to_owned()]);
    assert_eq!(columns(&mut php).await, expected);
    sqlx::raw_sql(PHP_SCHEMA).execute(&mut php).await.unwrap();
    php_insert(&mut php, 'R', true).await;
    assert_eq!(
        count(&mut php, "echoes").await,
        2,
        "the reusable echo is kept"
    );
    php.close().await.unwrap();
    let store = open(&path).await;
    assert!(
        store
            .reveal(&id('R'), &proof(7).1, || Ok(NOW + 1))
            .await
            .unwrap()
            .is_some(),
        "an echo written by PHP after a rollback opens again"
    );
}

/// Inserts a row the way the PHP backend of 1.1.2 did.
async fn php_insert(php: &mut SqliteConnection, letter: char, burn: bool) {
    sqlx::query(
        "INSERT INTO echoes (id, ciphertext, iv, access_token_hash, burn_after_reading, \
         created_at, expires_at, read_count, last_read_at) VALUES (?, ?, ?, ?, ?, ?, ?, 0, NULL)",
    )
    .bind(id(letter))
    .bind(CIPHERTEXT)
    .bind("V".repeat(16))
    .bind(proof(7).1)
    .bind(burn)
    .bind(NOW)
    .bind(NOW + 300)
    .execute(php)
    .await
    .unwrap();
}

async fn columns(connection: &mut SqliteConnection) -> Vec<String> {
    sqlx::query("SELECT name FROM pragma_table_info('echoes') ORDER BY cid")
        .fetch_all(connection)
        .await
        .unwrap()
        .iter()
        .map(|row| row.get(0))
        .collect()
}

/// The steps in docs/DATABASE.md for going back to 2.0.0, and forward again.
#[tokio::test]
async fn rollback_to_2_0_0_follows_the_documented_steps() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("echo.sqlite");
    let store = open(&path).await;
    assert!(store.create(&echo('V', false, 300), NOW).await.unwrap());
    store.close().await;

    // The migrations that 2.0.0 embedded.
    let old = directory.path().join("migrations-2.0.0");
    fs::create_dir(&old).unwrap();
    fs::copy(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("migrations/0001_initial_schema.sql"),
        old.join("0001_initial_schema.sql"),
    )
    .unwrap();
    let migrator = sqlx::migrate::Migrator::new(old.as_path()).await.unwrap();

    let mut connection = raw(&path).await;
    assert!(
        migrator.run(&mut connection).await.is_err(),
        "2.0.0 refuses before the step"
    );
    sqlx::query("DELETE FROM _sqlx_migrations WHERE version = 2")
        .execute(&mut connection)
        .await
        .unwrap();
    migrator.run(&mut connection).await.unwrap();
    sqlx::query("ALTER TABLE echoes DROP COLUMN max_failed_reveals")
        .execute(&mut connection)
        .await
        .unwrap();
    sqlx::query("ALTER TABLE echoes DROP COLUMN failed_reveals")
        .execute(&mut connection)
        .await
        .unwrap();
    connection.close().await.unwrap();

    let store = open(&path).await;
    assert!(
        store
            .reveal(&id('V'), &proof(7).1, || Ok(NOW + 1))
            .await
            .unwrap()
            .is_some()
    );
}

#[tokio::test]
async fn wrong_proofs_delete_an_echo_at_its_limit() {
    let directory = tempfile::tempdir().unwrap();
    let store = open(&directory.path().join("echo.sqlite")).await;
    let (right, wrong) = (proof(7).1, proof(8).1);
    let reveal = |letter, hash: &str| {
        let store = store.clone();
        let hash = hash.to_owned();
        async move {
            store
                .reveal(&id(letter), &hash, || Ok(NOW + 1))
                .await
                .unwrap()
                .is_some()
        }
    };

    let mut limited = echo('L', false, 300);
    limited.max_failed_reveals = Some(3);
    assert!(store.create(&limited, NOW).await.unwrap());
    assert!(store.create(&echo('U', false, 300), NOW).await.unwrap());

    assert!(!reveal('L', &wrong).await);
    assert!(!reveal('L', &wrong).await);
    assert!(
        reveal('L', &right).await,
        "two failures stay below a limit of three"
    );
    assert!(!reveal('L', &wrong).await);
    assert!(
        !reveal('L', &right).await,
        "the third failure deleted the echo"
    );

    for _ in 0..20 {
        assert!(!reveal('U', &wrong).await);
    }
    assert!(
        reveal('U', &right).await,
        "echoes without a limit are never locked"
    );
}

#[tokio::test]
async fn unknown_migrations_and_foreign_files_are_refused_untouched() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("newer.sqlite");
    open(&path).await.close().await;
    let mut newer = raw(&path).await;
    sqlx::query(
        "INSERT INTO _sqlx_migrations (version, description, success, checksum, execution_time) \
         VALUES (9999, 'from the future', 1, x'00', 0)",
    )
    .execute(&mut newer)
    .await
    .unwrap();
    newer.close().await.unwrap();
    let opened = Store::open(&path, Duration::from_secs(1), SECRET).await;
    assert!(matches!(opened, Err(StoreError::Migration(_))));

    let path = directory.path().join("not-a-database.sqlite");
    let content = "this is somebody's text file\n".repeat(100);
    fs::write(&path, &content).unwrap();
    assert!(
        Store::open(&path, Duration::from_secs(1), SECRET)
            .await
            .is_err()
    );
    assert_eq!(fs::read_to_string(&path).unwrap(), content);
}

#[tokio::test]
async fn burned_ciphertext_is_overwritten() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("echo.sqlite");
    let store = open(&path).await;
    store.create(&echo('A', true, 300), NOW).await.unwrap();
    store.cleanup(NOW).await.unwrap();
    let contains = |path: &Path| {
        fs::read(path)
            .unwrap()
            .windows(CIPHERTEXT.len())
            .any(|window| window == CIPHERTEXT.as_bytes())
    };
    assert!(
        contains(&path),
        "precondition: checkpointed to the main file"
    );
    store
        .reveal(&id('A'), &proof(7).1, || Ok(NOW))
        .await
        .unwrap()
        .unwrap();
    store.close().await;
    assert!(!contains(&path), "secure_delete must zero the row");
}
