//! Subtitle search DDL (FTS5 trigram index, short-gram index, triggers, and backfills).

use crate::db::Database;
use crate::error::AppResult;

const SEARCH_SCHEMA: &str = "
CREATE VIRTUAL TABLE subtitle_search_fts USING fts5(
    text,
    content='',
    columnsize=0,
    tokenize='trigram'
);
CREATE TRIGGER subtitle_search_subtitles_ai AFTER INSERT ON subtitles BEGIN
    INSERT INTO subtitle_search_fts(rowid, text) VALUES (new.id * 2, new.text);
END;
CREATE TRIGGER subtitle_search_subtitles_ad AFTER DELETE ON subtitles BEGIN
    INSERT INTO subtitle_search_fts(subtitle_search_fts, rowid, text)
    VALUES ('delete', old.id * 2, old.text);
END;
CREATE TRIGGER subtitle_search_subtitles_au AFTER UPDATE OF text ON subtitles BEGIN
    INSERT INTO subtitle_search_fts(subtitle_search_fts, rowid, text)
    VALUES ('delete', old.id * 2, old.text);
    INSERT INTO subtitle_search_fts(rowid, text) VALUES (new.id * 2, new.text);
END;
CREATE TRIGGER subtitle_search_translations_ai AFTER INSERT ON subtitle_translations BEGIN
    INSERT INTO subtitle_search_fts(rowid, text) VALUES (new.id * 2 + 1, new.text);
END;
CREATE TRIGGER subtitle_search_translations_ad AFTER DELETE ON subtitle_translations BEGIN
    INSERT INTO subtitle_search_fts(subtitle_search_fts, rowid, text)
    VALUES ('delete', old.id * 2 + 1, old.text);
END;
CREATE TRIGGER subtitle_search_translations_au AFTER UPDATE OF text ON subtitle_translations BEGIN
    INSERT INTO subtitle_search_fts(subtitle_search_fts, rowid, text)
    VALUES ('delete', old.id * 2 + 1, old.text);
    INSERT INTO subtitle_search_fts(rowid, text) VALUES (new.id * 2 + 1, new.text);
END;
INSERT INTO subtitle_search_fts(rowid, text)
SELECT id * 2, text FROM subtitles;
INSERT INTO subtitle_search_fts(rowid, text)
SELECT id * 2 + 1, text FROM subtitle_translations;
";

const SHORT_SEARCH_SCHEMA: &str = "
CREATE TABLE subtitle_search_grams (
    gram TEXT NOT NULL,
    subtitle_id INTEGER NOT NULL,
    search_rowid INTEGER NOT NULL,
    PRIMARY KEY (gram, subtitle_id, search_rowid)
) WITHOUT ROWID;
CREATE TRIGGER subtitle_search_grams_subtitles_ai AFTER INSERT ON subtitles BEGIN
    INSERT OR IGNORE INTO subtitle_search_grams(gram, subtitle_id, search_rowid)
    SELECT gram, new.id, new.id * 2
    FROM (
        WITH RECURSIVE
            base(txt, n) AS (SELECT LOWER(new.text), LENGTH(new.text)),
            pos(i) AS (
                SELECT 1 FROM base WHERE n >= 1
                UNION ALL
                SELECT i + 1 FROM pos, base WHERE i < n
            )
        SELECT SUBSTR(base.txt, pos.i, 1) AS gram FROM pos, base
        UNION
        SELECT SUBSTR(base.txt, pos.i, 2) AS gram FROM pos, base WHERE pos.i < base.n
    );
END;
CREATE TRIGGER subtitle_search_grams_subtitles_ad AFTER DELETE ON subtitles BEGIN
    DELETE FROM subtitle_search_grams
    WHERE subtitle_id = old.id
      AND search_rowid = old.id * 2
      AND gram IN (
          WITH RECURSIVE
              base(txt, n) AS (SELECT LOWER(old.text), LENGTH(old.text)),
              pos(i) AS (
                  SELECT 1 FROM base WHERE n >= 1
                  UNION ALL
                  SELECT i + 1 FROM pos, base WHERE i < n
              )
          SELECT SUBSTR(base.txt, pos.i, 1) FROM pos, base
          UNION
          SELECT SUBSTR(base.txt, pos.i, 2) FROM pos, base WHERE pos.i < base.n
      );
END;
CREATE TRIGGER subtitle_search_grams_subtitles_au AFTER UPDATE OF text ON subtitles BEGIN
    DELETE FROM subtitle_search_grams
    WHERE subtitle_id = old.id
      AND search_rowid = old.id * 2
      AND gram IN (
          WITH RECURSIVE
              base(txt, n) AS (SELECT LOWER(old.text), LENGTH(old.text)),
              pos(i) AS (
                  SELECT 1 FROM base WHERE n >= 1
                  UNION ALL
                  SELECT i + 1 FROM pos, base WHERE i < n
              )
          SELECT SUBSTR(base.txt, pos.i, 1) FROM pos, base
          UNION
          SELECT SUBSTR(base.txt, pos.i, 2) FROM pos, base WHERE pos.i < base.n
      );
    INSERT OR IGNORE INTO subtitle_search_grams(gram, subtitle_id, search_rowid)
    SELECT gram, new.id, new.id * 2
    FROM (
        WITH RECURSIVE
            base(txt, n) AS (SELECT LOWER(new.text), LENGTH(new.text)),
            pos(i) AS (
                SELECT 1 FROM base WHERE n >= 1
                UNION ALL
                SELECT i + 1 FROM pos, base WHERE i < n
            )
        SELECT SUBSTR(base.txt, pos.i, 1) AS gram FROM pos, base
        UNION
        SELECT SUBSTR(base.txt, pos.i, 2) AS gram FROM pos, base WHERE pos.i < base.n
    );
END;
CREATE TRIGGER subtitle_search_grams_translations_ai AFTER INSERT ON subtitle_translations BEGIN
    INSERT OR IGNORE INTO subtitle_search_grams(gram, subtitle_id, search_rowid)
    SELECT gram, new.subtitle_id, new.id * 2 + 1
    FROM (
        WITH RECURSIVE
            base(txt, n) AS (SELECT LOWER(new.text), LENGTH(new.text)),
            pos(i) AS (
                SELECT 1 FROM base WHERE n >= 1
                UNION ALL
                SELECT i + 1 FROM pos, base WHERE i < n
            )
        SELECT SUBSTR(base.txt, pos.i, 1) AS gram FROM pos, base
        UNION
        SELECT SUBSTR(base.txt, pos.i, 2) AS gram FROM pos, base WHERE pos.i < base.n
    );
END;
CREATE TRIGGER subtitle_search_grams_translations_ad AFTER DELETE ON subtitle_translations BEGIN
    DELETE FROM subtitle_search_grams
    WHERE subtitle_id = old.subtitle_id
      AND search_rowid = old.id * 2 + 1
      AND gram IN (
          WITH RECURSIVE
              base(txt, n) AS (SELECT LOWER(old.text), LENGTH(old.text)),
              pos(i) AS (
                  SELECT 1 FROM base WHERE n >= 1
                  UNION ALL
                  SELECT i + 1 FROM pos, base WHERE i < n
              )
          SELECT SUBSTR(base.txt, pos.i, 1) FROM pos, base
          UNION
          SELECT SUBSTR(base.txt, pos.i, 2) FROM pos, base WHERE pos.i < base.n
      );
END;
CREATE TRIGGER subtitle_search_grams_translations_au AFTER UPDATE OF text ON subtitle_translations BEGIN
    DELETE FROM subtitle_search_grams
    WHERE subtitle_id = old.subtitle_id
      AND search_rowid = old.id * 2 + 1
      AND gram IN (
          WITH RECURSIVE
              base(txt, n) AS (SELECT LOWER(old.text), LENGTH(old.text)),
              pos(i) AS (
                  SELECT 1 FROM base WHERE n >= 1
                  UNION ALL
                  SELECT i + 1 FROM pos, base WHERE i < n
              )
          SELECT SUBSTR(base.txt, pos.i, 1) FROM pos, base
          UNION
          SELECT SUBSTR(base.txt, pos.i, 2) FROM pos, base WHERE pos.i < base.n
      );
    INSERT OR IGNORE INTO subtitle_search_grams(gram, subtitle_id, search_rowid)
    SELECT gram, new.subtitle_id, new.id * 2 + 1
    FROM (
        WITH RECURSIVE
            base(txt, n) AS (SELECT LOWER(new.text), LENGTH(new.text)),
            pos(i) AS (
                SELECT 1 FROM base WHERE n >= 1
                UNION ALL
                SELECT i + 1 FROM pos, base WHERE i < n
            )
        SELECT SUBSTR(base.txt, pos.i, 1) AS gram FROM pos, base
        UNION
        SELECT SUBSTR(base.txt, pos.i, 2) AS gram FROM pos, base WHERE pos.i < base.n
    );
END;
INSERT OR IGNORE INTO subtitle_search_grams(gram, subtitle_id, search_rowid)
SELECT gram, subtitle_id, search_rowid
FROM (
    WITH RECURSIVE docs(subtitle_id, search_rowid, txt, n) AS (
        SELECT id, id * 2, LOWER(text), LENGTH(text)
        FROM subtitles
        WHERE LENGTH(text) >= 1
        UNION ALL
        SELECT subtitle_id, id * 2 + 1, LOWER(text), LENGTH(text)
        FROM subtitle_translations
        WHERE LENGTH(text) >= 1
    ),
    pos(subtitle_id, search_rowid, i, txt, n) AS (
        SELECT subtitle_id, search_rowid, 1, txt, n FROM docs
        UNION ALL
        SELECT subtitle_id, search_rowid, i + 1, txt, n FROM pos WHERE i < n
    )
    SELECT SUBSTR(txt, i, 1) AS gram, subtitle_id, search_rowid FROM pos
    UNION ALL
    SELECT SUBSTR(txt, i, 2) AS gram, subtitle_id, search_rowid FROM pos WHERE i < n
);
";

impl Database {
    pub(in crate::db) fn initialize_subtitle_search(&mut self) -> AppResult<()> {
        let fts_exists = self.conn.query_row(
            "SELECT EXISTS(
                SELECT 1 FROM sqlite_schema
                WHERE type = 'table' AND name = 'subtitle_search_fts'
             )",
            [],
            |row| row.get::<_, bool>(0),
        )?;
        if !fts_exists {
            let transaction = self.conn.transaction()?;
            transaction.execute_batch(SEARCH_SCHEMA)?;
            transaction.commit()?;
        }

        let grams_exists = self.conn.query_row(
            "SELECT EXISTS(
                SELECT 1 FROM sqlite_schema
                WHERE type = 'table' AND name = 'subtitle_search_grams'
             )",
            [],
            |row| row.get::<_, bool>(0),
        )?;
        if !grams_exists {
            let transaction = self.conn.transaction()?;
            transaction.execute_batch(SHORT_SEARCH_SCHEMA)?;
            transaction.commit()?;
        }

        Ok(())
    }
}
