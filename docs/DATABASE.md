# Database

ECHO keeps its data in one SQLite file, named by `ECHO_DSN`.

## Settings

| Setting | Value | Reason |
|---|---|---|
| `journal_mode` | `WAL` | Readers such as backups do not block the server |
| `synchronous` | `NORMAL` | See below |
| `secure_delete` | `ON` | Deleted ciphertext is overwritten with zeros |
| `foreign_keys` | `ON` | Safe default; the schema has none today |
| Busy timeout | 5 seconds | `ECHO_DB_BUSY_TIMEOUT_MS` |

### Is WAL suitable?

WAL suits a single host with short transactions, which is how ECHO runs. It has two consequences:

- **The file must be on a local disk.** WAL needs shared memory, which network file systems do not provide reliably.
- **A power failure can undo the last transactions.** With `synchronous = NORMAL`, a commit survives a crash of the process, but the latest commits can be lost if the operating system crashes or loses power. The database stays consistent, but a message burned just before could become available again. PHP releases had the same setting. The access proof is still required to retrieve it.

## Transactions

Every operation that reads before it writes uses `BEGIN IMMEDIATE`, which takes the database's only write lock before the first read. Concurrent reveals are therefore serialized by SQLite, even between processes. The current time is read after the lock is acquired, so waiting cannot extend a message's lifetime.

Each server process uses a single connection. Every operation writes, so additional connections would only wait for each other: with 32 parallel clients, four connections gave the same throughput but twice the 99th-percentile latency.

## Migrations

Migrations are in `rust/migrations` and are embedded in the executable. At startup, pending ones run in a single transaction: either all succeed or the file is unchanged. SQLx records them in `_sqlx_migrations`. The server refuses to open a database with a migration that it does not know.

To add a migration, create `rust/migrations/NNNN_description.sql`. Never edit one that has been released, because its checksum is recorded in existing databases.

## Upgrading from PHP (1.1.2 or earlier)

The schema is identical. The first start only adds the `_sqlx_migrations` table.

With Docker Compose:

```bash
docker compose stop
docker compose up --build --detach
```

The container runs as user 33, the owner of the data volume in the PHP image. The container port changed from 80 to 8080; the published port is still 8080.

Without Docker, stop PHP and start the server with the same `ECHO_DSN`. If you never set it, your data is in `backend/var/echo.sqlite`, and the new default is `var/echo.sqlite`. Move the file, together with any `-wal` and `-shm` files next to it:

```bash
mkdir -p var && mv backend/var/echo.sqlite* var/
```

## Rolling back

### To 2.0.0

Release 2.1.0 adds migration 2, which adds the columns `max_failed_reveals` and `failed_reveals`. Release 2.0.0 refuses a database with a migration that it does not know, so remove the record first. Stop the server and run:

```sql
DELETE FROM _sqlx_migrations WHERE version = 2;
```

Release 2.0.0 ignores the two columns. Links made by 2.1.0 use format 2, which the 2.0.0 client does not know, so they no longer open. Links made before still do. If you upgrade again, remove the columns first, because migration 2 adds them:

```sql
ALTER TABLE echoes DROP COLUMN max_failed_reveals;
ALTER TABLE echoes DROP COLUMN failed_reveals;
```

### To PHP 1.1.2

Stop the server and start the PHP release on the same file. It ignores the additional table and the two columns from 2.1.0. To remove the table as well:

```sql
DROP TABLE _sqlx_migrations;
```

## Backups

See [the backup policy](../SECURITY.md#backup-policy) first: backups can preserve messages that should be gone. If you need a copy, use `sqlite3 echo.sqlite ".backup copy.sqlite"`. Copying the file alone misses recent changes in the WAL.
