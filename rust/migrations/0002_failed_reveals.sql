-- ECHO 2.1.0: echoes with a passphrase are deleted after a number of wrong reveals.
-- Rows written by earlier releases keep NULL, which means no limit.
ALTER TABLE echoes ADD COLUMN max_failed_reveals INTEGER NULL
    CHECK (max_failed_reveals BETWEEN 1 AND 10);
ALTER TABLE echoes ADD COLUMN failed_reveals INTEGER NOT NULL DEFAULT 0
    CHECK (failed_reveals >= 0);
