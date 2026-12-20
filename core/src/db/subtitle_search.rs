use std::collections::{BTreeSet, HashMap};

use rusqlite::params_from_iter;
use rusqlite::types::Value as SqlValue;
use serde::Serialize;

use super::Database;
use crate::error::AppResult;
use crate::models::Subtitle;

const FTS_MIN_QUERY_CHARS: usize = 3;
const MAX_SPEAKER_FACETS: usize = 200;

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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SubtitleMatchField {
    #[default]
    All,
    Original,
    Translation,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SubtitleSearchSort {
    #[default]
    Relevance,
    Newest,
    Oldest,
}

#[derive(Debug, Clone, Default)]
pub struct SubtitleSearchRequest {
    pub query: Option<String>,
    pub conversation_id: Option<String>,
    pub sources: Vec<String>,
    pub language: Option<String>,
    pub target_language: Option<String>,
    pub match_in: SubtitleMatchField,
    pub speaker_id: Option<String>,
    pub speaker_query: Option<String>,
    pub from: Option<String>,
    pub to: Option<String>,
    pub sort: SubtitleSearchSort,
    pub limit: u32,
    pub offset: u32,
}

impl SubtitleSearchRequest {
    pub fn has_filters(&self) -> bool {
        self.conversation_id
            .as_deref()
            .is_some_and(|v| !v.trim().is_empty())
            || !self.sources.is_empty()
            || self
                .language
                .as_deref()
                .is_some_and(|v| !v.trim().is_empty())
            || self
                .target_language
                .as_deref()
                .is_some_and(|v| !v.trim().is_empty())
            || self
                .speaker_id
                .as_deref()
                .is_some_and(|v| !v.trim().is_empty())
            || self
                .speaker_query
                .as_deref()
                .is_some_and(|v| !v.trim().is_empty())
            || self.from.as_deref().is_some_and(|v| !v.trim().is_empty())
            || self.to.as_deref().is_some_and(|v| !v.trim().is_empty())
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct SubtitleSearchPage {
    pub items: Vec<SubtitleSearchHit>,
    pub has_more: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct SubtitleSearchHit {
    pub subtitle: Subtitle,
    pub matched_field: &'static str,
    pub matched_text: String,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct SubtitleSearchSpeakerFacet {
    pub id: String,
    pub display_name: Option<String>,
    pub user_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct SubtitleSearchFacets {
    pub speakers: Vec<SubtitleSearchSpeakerFacet>,
    pub languages: Vec<String>,
}

#[derive(Debug, Default)]
struct ParsedQuery {
    positive: Vec<String>,
    excluded: Vec<String>,
}

impl Database {
    pub(super) fn initialize_subtitle_search(&mut self) -> AppResult<()> {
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

    #[cfg(test)]
    pub fn search_subtitles(
        &self,
        query: &str,
        limit: u32,
        offset: u32,
    ) -> AppResult<SubtitleSearchPage> {
        self.search_subtitles_filtered(&SubtitleSearchRequest {
            query: Some(query.to_owned()),
            limit,
            offset,
            ..Default::default()
        })
    }

    pub fn search_subtitles_filtered(
        &self,
        request: &SubtitleSearchRequest,
    ) -> AppResult<SubtitleSearchPage> {
        let parsed = request
            .query
            .as_deref()
            .map(parse_search_tokens)
            .unwrap_or_default();
        let mut long_terms = Vec::new();
        let mut short_terms = Vec::new();
        for term in parsed.positive {
            if term.chars().count() >= FTS_MIN_QUERY_CHARS {
                long_terms.push(term);
            } else {
                short_terms.push(term);
            }
        }
        let short_terms = normalize_short_terms(short_terms);

        let candidates = if long_terms.is_empty() && short_terms.is_empty() {
            self.search_filter_only_candidates(request, &parsed.excluded)?
        } else if short_terms.is_empty() {
            self.search_fts_subtitle_candidates(request, &long_terms, &parsed.excluded)?
        } else if long_terms.is_empty() {
            self.search_short_subtitle_candidates(request, &short_terms, &parsed.excluded)?
        } else {
            self.search_mixed_subtitle_candidates(
                request,
                &long_terms,
                &short_terms,
                &parsed.excluded,
            )?
        };
        let has_more = candidates.len() > request.limit as usize;
        let page: Vec<(i64, i64)> = candidates
            .into_iter()
            .take(request.limit as usize)
            .collect();
        let subtitle_ids: Vec<i64> = page.iter().map(|&(subtitle_id, _)| subtitle_id).collect();
        let mut subtitles = self.subtitles_by_ids(&subtitle_ids)?;
        let translation_ids: Vec<i64> = page
            .iter()
            .filter_map(|&(_, search_rowid)| {
                (search_rowid % 2 != 0).then_some((search_rowid - 1) / 2)
            })
            .collect();
        let mut translation_texts = self.translation_texts_by_ids(&translation_ids)?;
        let mut items = Vec::with_capacity(page.len());
        for (subtitle_id, search_rowid) in page {
            let Some(subtitle) = subtitles.remove(&subtitle_id) else {
                continue;
            };
            let (matched_field, matched_text) = if search_rowid % 2 == 0 {
                ("original", subtitle.text.clone())
            } else {
                let translation_id = (search_rowid - 1) / 2;
                let text = translation_texts.remove(&translation_id);
                ("translation", text.unwrap_or_else(|| subtitle.text.clone()))
            };
            items.push(SubtitleSearchHit {
                subtitle,
                matched_field,
                matched_text,
            });
        }
        Ok(SubtitleSearchPage { items, has_more })
    }

    pub fn subtitle_search_facets(
        &self,
        conversation_id: Option<&str>,
    ) -> AppResult<SubtitleSearchFacets> {
        let conv = conversation_id.map(str::trim).filter(|v| !v.is_empty());
        let mut by_user_id: HashMap<String, SubtitleSearchSpeakerFacet> = HashMap::new();
        let mut by_name: HashMap<String, SubtitleSearchSpeakerFacet> = HashMap::new();
        let speaker_sql = if conv.is_some() {
            "SELECT
                 json_extract(speaker, '$.display_name') AS sp_name,
                 json_extract(speaker, '$.user_id') AS sp_uid
             FROM subtitles
             WHERE conversation_id = ?1
               AND speaker IS NOT NULL
               AND json_valid(speaker)
               AND (
                   TRIM(COALESCE(json_extract(speaker, '$.display_name'), '')) <> ''
                   OR TRIM(COALESCE(json_extract(speaker, '$.user_id'), '')) <> ''
               )
             ORDER BY id DESC"
        } else {
            "SELECT
                 json_extract(speaker, '$.display_name') AS sp_name,
                 json_extract(speaker, '$.user_id') AS sp_uid
             FROM subtitles
             WHERE speaker IS NOT NULL
               AND json_valid(speaker)
               AND (
                   TRIM(COALESCE(json_extract(speaker, '$.display_name'), '')) <> ''
                   OR TRIM(COALESCE(json_extract(speaker, '$.user_id'), '')) <> ''
               )
             ORDER BY id DESC"
        };
        let mut statement = self.conn.prepare(speaker_sql)?;
        let rows = if let Some(cid) = conv {
            statement.query([cid])?
        } else {
            statement.query([])?
        };
        let mut rows = rows;
        while let Some(row) = rows.next()? {
            let display_name = row
                .get::<_, Option<String>>(0)?
                .map(|v| v.trim().to_owned())
                .filter(|v| !v.is_empty());
            let user_id = row
                .get::<_, Option<String>>(1)?
                .map(|v| v.trim().to_owned())
                .filter(|v| !v.is_empty());
            if display_name.is_none()
                && !user_id
                    .as_deref()
                    .is_some_and(crate::models::is_vrchat_user_id)
            {
                continue;
            }
            if let Some(uid) = user_id {
                by_user_id
                    .entry(uid.clone())
                    .and_modify(|existing| {
                        if existing.display_name.is_none() {
                            existing.display_name = display_name.clone();
                        }
                    })
                    .or_insert(SubtitleSearchSpeakerFacet {
                        id: uid.clone(),
                        display_name,
                        user_id: Some(uid),
                    });
            } else if let Some(name) = display_name {
                by_name
                    .entry(name.to_lowercase())
                    .or_insert_with(|| SubtitleSearchSpeakerFacet {
                        id: format!("name:{name}"),
                        display_name: Some(name),
                        user_id: None,
                    });
            }
        }
        let known_names: std::collections::HashSet<String> = by_user_id
            .values()
            .filter_map(|speaker| speaker.display_name.as_deref().map(str::to_lowercase))
            .collect();
        let mut speakers: Vec<SubtitleSearchSpeakerFacet> = by_user_id
            .into_values()
            .chain(
                by_name
                    .into_iter()
                    .filter(|(key, _)| !known_names.contains(key))
                    .map(|(_, facet)| facet),
            )
            .collect();
        speakers.sort_by(|a, b| {
            let a_label = a
                .display_name
                .as_deref()
                .or(a.user_id.as_deref())
                .unwrap_or(&a.id);
            let b_label = b
                .display_name
                .as_deref()
                .or(b.user_id.as_deref())
                .unwrap_or(&b.id);
            a_label
                .to_lowercase()
                .cmp(&b_label.to_lowercase())
                .then_with(|| a.id.cmp(&b.id))
        });
        speakers.truncate(MAX_SPEAKER_FACETS);

        let lang_sql = if conv.is_some() {
            "SELECT DISTINCT language FROM subtitles
             WHERE conversation_id = ?1 AND language IS NOT NULL AND TRIM(language) <> ''"
        } else {
            "SELECT DISTINCT language FROM subtitles
             WHERE language IS NOT NULL AND TRIM(language) <> ''"
        };
        let mut lang_stmt = self.conn.prepare(lang_sql)?;
        let mut lang_rows = if let Some(cid) = conv {
            lang_stmt.query([cid])?
        } else {
            lang_stmt.query([])?
        };
        let mut lang_set = BTreeSet::new();
        while let Some(row) = lang_rows.next()? {
            let lang: String = row.get(0)?;
            let trimmed = lang.trim();
            if !trimmed.is_empty() {
                lang_set.insert(trimmed.to_owned());
            }
        }
        Ok(SubtitleSearchFacets {
            speakers,
            languages: lang_set.into_iter().collect(),
        })
    }

    fn translation_texts_by_ids(&self, ids: &[i64]) -> AppResult<HashMap<i64, String>> {
        let mut texts = HashMap::with_capacity(ids.len());
        for chunk in ids.chunks(500) {
            let placeholders = vec!["?"; chunk.len()].join(", ");
            let sql =
                format!("SELECT id, text FROM subtitle_translations WHERE id IN ({placeholders})");
            let mut statement = self.conn.prepare(&sql)?;
            let mut rows = statement.query(params_from_iter(chunk))?;
            while let Some(row) = rows.next()? {
                texts.insert(row.get(0)?, row.get(1)?);
            }
        }
        Ok(texts)
    }

    fn search_filter_only_candidates(
        &self,
        request: &SubtitleSearchRequest,
        excluded: &[String],
    ) -> AppResult<Vec<(i64, i64)>> {
        let mut conditions = Vec::new();
        let mut params: Vec<SqlValue> = Vec::new();
        push_subtitle_filters(request, "s", None, &mut conditions, &mut params);
        for term in excluded {
            conditions.push("LOWER(s.text) NOT LIKE LOWER(?) ESCAPE '\\'".to_owned());
            params.push(like_contains(term).into());
        }
        let where_clause = if conditions.is_empty() {
            String::new()
        } else {
            format!("WHERE {}", conditions.join(" AND "))
        };
        let order_dir = match request.sort {
            SubtitleSearchSort::Oldest => "ASC",
            SubtitleSearchSort::Relevance | SubtitleSearchSort::Newest => "DESC",
        };
        let fetch_limit = i64::from(request.limit.saturating_add(1));
        let offset = i64::from(request.offset);
        params.push(fetch_limit.into());
        params.push(offset.into());
        let sql = format!(
            "SELECT s.id, s.id * 2
             FROM subtitles AS s
             {where_clause}
             ORDER BY s.id {order_dir}
             LIMIT ? OFFSET ?"
        );
        let mut statement = self.conn.prepare(&sql)?;
        let candidates = statement
            .query_map(params_from_iter(params), |row| {
                Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(candidates)
    }

    fn search_fts_subtitle_candidates(
        &self,
        request: &SubtitleSearchRequest,
        positive: &[String],
        excluded: &[String],
    ) -> AppResult<Vec<(i64, i64)>> {
        let expression = positive
            .iter()
            .map(|term| format!("\"{}\"", term.replace('"', "\"\"")))
            .collect::<Vec<_>>()
            .join(" AND ");
        let mut conditions = Vec::new();
        let mut params: Vec<SqlValue> = vec![expression.into()];
        match request.match_in {
            SubtitleMatchField::All => {}
            SubtitleMatchField::Original => conditions.push("fts.rowid % 2 = 0".to_owned()),
            SubtitleMatchField::Translation => conditions.push("fts.rowid % 2 = 1".to_owned()),
        }
        push_subtitle_filters(request, "s", Some("t"), &mut conditions, &mut params);
        for term in excluded {
            conditions.push(
                "LOWER(CASE WHEN fts.rowid % 2 = 0 THEN s.text ELSE t.text END) NOT LIKE LOWER(?) ESCAPE '\\'"
                    .to_owned(),
            );
            params.push(like_contains(term).into());
        }
        let extra_where = if conditions.is_empty() {
            String::new()
        } else {
            format!("WHERE {}", conditions.join(" AND "))
        };
        let outer_order = match request.sort {
            SubtitleSearchSort::Relevance => "ORDER BY search_rank, subtitle_id DESC",
            SubtitleSearchSort::Newest => "ORDER BY subtitle_id DESC",
            SubtitleSearchSort::Oldest => "ORDER BY subtitle_id ASC",
        };
        let fetch_limit = i64::from(request.limit.saturating_add(1));
        let offset = i64::from(request.offset);
        params.push(fetch_limit.into());
        params.push(offset.into());
        let sql = format!(
            "WITH matches AS (
                SELECT
                    s.id AS subtitle_id,
                    fts.rowid AS search_rowid,
                    fts.rank AS search_rank,
                    ROW_NUMBER() OVER (
                        PARTITION BY s.id
                        ORDER BY fts.rank, fts.rowid
                    ) AS match_order
                FROM subtitle_search_fts(?) AS fts
                LEFT JOIN subtitle_translations AS t
                  ON fts.rowid % 2 = 1
                 AND t.id = (fts.rowid - 1) / 2
                JOIN subtitles AS s
                  ON s.id = CASE
                      WHEN fts.rowid % 2 = 0 THEN fts.rowid / 2
                      ELSE t.subtitle_id
                  END
                {extra_where}
            )
            SELECT subtitle_id, search_rowid
            FROM matches
            WHERE match_order = 1
            {outer_order}
            LIMIT ? OFFSET ?"
        );
        let mut statement = self.conn.prepare(&sql)?;
        let candidates = statement
            .query_map(params_from_iter(params), |row| {
                Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(candidates)
    }

    fn search_short_subtitle_candidates(
        &self,
        request: &SubtitleSearchRequest,
        short_terms: &[String],
        excluded: &[String],
    ) -> AppResult<Vec<(i64, i64)>> {
        let (sql, params) = build_short_subtitle_query(request, short_terms, excluded);
        let mut statement = self.conn.prepare(&sql)?;
        let candidates = statement
            .query_map(params_from_iter(params), |row| {
                Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(candidates)
    }

    fn search_mixed_subtitle_candidates(
        &self,
        request: &SubtitleSearchRequest,
        long_terms: &[String],
        short_terms: &[String],
        excluded: &[String],
    ) -> AppResult<Vec<(i64, i64)>> {
        let (sql, params) = build_mixed_subtitle_query(request, long_terms, short_terms, excluded);
        let mut statement = self.conn.prepare(&sql)?;
        let candidates = statement
            .query_map(params_from_iter(params), |row| {
                Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(candidates)
    }

    #[cfg(test)]
    pub(super) fn explain_subtitle_search_query_plan(
        &self,
        request: &SubtitleSearchRequest,
    ) -> AppResult<Vec<String>> {
        let parsed = request
            .query
            .as_deref()
            .map(parse_search_tokens)
            .unwrap_or_default();
        let mut long_terms = Vec::new();
        let mut short_terms = Vec::new();
        for term in parsed.positive {
            if term.chars().count() >= FTS_MIN_QUERY_CHARS {
                long_terms.push(term);
            } else {
                short_terms.push(term);
            }
        }
        let short_terms = normalize_short_terms(short_terms);
        let (sql, params) = if long_terms.is_empty() && !short_terms.is_empty() {
            build_short_subtitle_query(request, &short_terms, &parsed.excluded)
        } else if !long_terms.is_empty() && !short_terms.is_empty() {
            build_mixed_subtitle_query(request, &long_terms, &short_terms, &parsed.excluded)
        } else {
            return Ok(Vec::new());
        };
        let explain_sql = format!("EXPLAIN QUERY PLAN {sql}");
        let mut statement = self.conn.prepare(&explain_sql)?;
        let details = statement
            .query_map(params_from_iter(params), |row| row.get::<_, String>(3))?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(details)
    }
}

fn build_short_subtitle_query(
    request: &SubtitleSearchRequest,
    short_terms: &[String],
    excluded: &[String],
) -> (String, Vec<SqlValue>) {
    let mut params: Vec<SqlValue> = Vec::new();
    let mut conditions = Vec::new();

    conditions.push("g0.gram = LOWER(?)".to_owned());
    params.push(short_terms[0].clone().into());

    for term in &short_terms[1..] {
        conditions.push(
            "EXISTS (
                SELECT 1
                FROM subtitle_search_grams AS g_extra
                WHERE g_extra.gram = LOWER(?)
                  AND g_extra.subtitle_id = g0.subtitle_id
                  AND g_extra.search_rowid = g0.search_rowid
            )"
            .to_owned(),
        );
        params.push(term.clone().into());
    }

    match request.match_in {
        SubtitleMatchField::All => {}
        SubtitleMatchField::Original => conditions.push("g0.search_rowid % 2 = 0".to_owned()),
        SubtitleMatchField::Translation => conditions.push("g0.search_rowid % 2 = 1".to_owned()),
    }
    push_subtitle_filters(request, "s", Some("t"), &mut conditions, &mut params);
    for term in excluded {
        conditions.push(
            "LOWER(CASE WHEN g0.search_rowid % 2 = 0 THEN s.text ELSE t.text END) NOT LIKE LOWER(?) ESCAPE '\\'"
                .to_owned(),
        );
        params.push(like_contains(term).into());
    }

    let where_clause = format!("WHERE {}", conditions.join(" AND "));
    let order_dir = match request.sort {
        SubtitleSearchSort::Oldest => "ASC",
        SubtitleSearchSort::Relevance | SubtitleSearchSort::Newest => "DESC",
    };
    let fetch_limit = i64::from(request.limit.saturating_add(1));
    let offset = i64::from(request.offset);
    params.push(fetch_limit.into());
    params.push(offset.into());

    let sql = format!(
        "SELECT
            g0.subtitle_id AS subtitle_id,
            COALESCE(
                MIN(CASE WHEN g0.search_rowid % 2 = 0 THEN g0.search_rowid END),
                MIN(g0.search_rowid)
            ) AS search_rowid
         FROM subtitle_search_grams AS g0
         JOIN subtitles AS s
           ON s.id = g0.subtitle_id
         LEFT JOIN subtitle_translations AS t
           ON g0.search_rowid % 2 = 1
          AND t.id = (g0.search_rowid - 1) / 2
         {where_clause}
         GROUP BY g0.subtitle_id
         ORDER BY g0.subtitle_id {order_dir}
         LIMIT ? OFFSET ?"
    );
    (sql, params)
}

fn build_mixed_subtitle_query(
    request: &SubtitleSearchRequest,
    long_terms: &[String],
    short_terms: &[String],
    excluded: &[String],
) -> (String, Vec<SqlValue>) {
    let expression = long_terms
        .iter()
        .map(|term| format!("\"{}\"", term.replace('"', "\"\"")))
        .collect::<Vec<_>>()
        .join(" AND ");
    let mut conditions = Vec::new();
    let mut params: Vec<SqlValue> = vec![expression.into()];
    for term in short_terms {
        conditions.push(
            "EXISTS (
                SELECT 1
                FROM subtitle_search_grams AS g
                WHERE g.gram = LOWER(?)
                  AND g.subtitle_id = s.id
                  AND g.search_rowid = fts.rowid
            )"
            .to_owned(),
        );
        params.push(term.clone().into());
    }
    match request.match_in {
        SubtitleMatchField::All => {}
        SubtitleMatchField::Original => conditions.push("fts.rowid % 2 = 0".to_owned()),
        SubtitleMatchField::Translation => conditions.push("fts.rowid % 2 = 1".to_owned()),
    }
    push_subtitle_filters(request, "s", Some("t"), &mut conditions, &mut params);
    for term in excluded {
        conditions.push(
            "LOWER(CASE WHEN fts.rowid % 2 = 0 THEN s.text ELSE t.text END) NOT LIKE LOWER(?) ESCAPE '\\'"
                .to_owned(),
        );
        params.push(like_contains(term).into());
    }
    let extra_where = format!("WHERE {}", conditions.join(" AND "));
    let outer_order = match request.sort {
        SubtitleSearchSort::Relevance => "ORDER BY search_rank, subtitle_id DESC",
        SubtitleSearchSort::Newest => "ORDER BY subtitle_id DESC",
        SubtitleSearchSort::Oldest => "ORDER BY subtitle_id ASC",
    };
    let fetch_limit = i64::from(request.limit.saturating_add(1));
    let offset = i64::from(request.offset);
    params.push(fetch_limit.into());
    params.push(offset.into());
    let sql = format!(
        "WITH matches AS (
            SELECT
                s.id AS subtitle_id,
                fts.rowid AS search_rowid,
                fts.rank AS search_rank,
                ROW_NUMBER() OVER (
                    PARTITION BY s.id
                    ORDER BY fts.rowid % 2, fts.rank, fts.rowid
                ) AS match_order
            FROM subtitle_search_fts(?) AS fts
            LEFT JOIN subtitle_translations AS t
              ON fts.rowid % 2 = 1
             AND t.id = (fts.rowid - 1) / 2
            JOIN subtitles AS s
              ON s.id = CASE
                  WHEN fts.rowid % 2 = 0 THEN fts.rowid / 2
                  ELSE t.subtitle_id
              END
            {extra_where}
        )
        SELECT subtitle_id, search_rowid
        FROM matches
        WHERE match_order = 1
        {outer_order}
        LIMIT ? OFFSET ?"
    );
    (sql, params)
}

fn normalize_short_terms(terms: Vec<String>) -> Vec<String> {
    let mut seen = std::collections::HashSet::with_capacity(terms.len());
    let mut unique = Vec::with_capacity(terms.len());
    for term in terms {
        if seen.insert(term.to_ascii_lowercase()) {
            unique.push(term);
        }
    }
    // Prefer 2-character grams first so the driving range scan is more selective.
    unique.sort_by_key(|term| std::cmp::Reverse(term.chars().count()));
    unique
}

fn push_subtitle_filters(
    request: &SubtitleSearchRequest,
    subtitle_alias: &str,
    translation_alias: Option<&str>,
    conditions: &mut Vec<String>,
    params: &mut Vec<SqlValue>,
) {
    if let Some(conv_id) = request
        .conversation_id
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty())
    {
        conditions.push(format!("{subtitle_alias}.conversation_id = ?"));
        params.push(conv_id.to_owned().into());
    }
    if !request.sources.is_empty() {
        let placeholders = vec!["?"; request.sources.len()].join(", ");
        conditions.push(format!("{subtitle_alias}.source IN ({placeholders})"));
        for source in &request.sources {
            params.push(source.clone().into());
        }
    }
    if let Some(language) = request
        .language
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty())
    {
        conditions.push(format!("LOWER({subtitle_alias}.language) = LOWER(?)"));
        params.push(language.to_owned().into());
    }
    if let Some(target_language) = request
        .target_language
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty())
    {
        match translation_alias {
            Some("t") => {
                conditions.push(format!(
                    "((t.id IS NOT NULL AND LOWER(t.target_language) = LOWER(?))
                      OR (t.id IS NULL AND EXISTS (
                          SELECT 1 FROM subtitle_translations AS st
                          WHERE st.subtitle_id = {subtitle_alias}.id
                            AND LOWER(st.target_language) = LOWER(?)
                      )))"
                ));
                params.push(target_language.to_owned().into());
                params.push(target_language.to_owned().into());
            }
            Some(alias) => {
                conditions.push(format!("LOWER({alias}.target_language) = LOWER(?)"));
                params.push(target_language.to_owned().into());
            }
            None => {
                conditions.push(format!(
                    "EXISTS (
                        SELECT 1 FROM subtitle_translations AS st
                        WHERE st.subtitle_id = {subtitle_alias}.id
                          AND LOWER(st.target_language) = LOWER(?)
                    )"
                ));
                params.push(target_language.to_owned().into());
            }
        }
    }
    if let Some(speaker_id) = request
        .speaker_id
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty())
    {
        if let Some(name) = speaker_id
            .strip_prefix("name:")
            .map(str::trim)
            .filter(|v| !v.is_empty())
        {
            conditions.push(format!(
                "{subtitle_alias}.speaker IS NOT NULL AND json_valid({subtitle_alias}.speaker)
                 AND LOWER(TRIM(COALESCE(json_extract({subtitle_alias}.speaker, '$.display_name'), ''))) = LOWER(?)"
            ));
            params.push(name.to_owned().into());
        } else {
            conditions.push(format!(
                "{subtitle_alias}.speaker IS NOT NULL AND json_valid({subtitle_alias}.speaker)
                 AND (json_extract({subtitle_alias}.speaker, '$.id') = ?
                      OR json_extract({subtitle_alias}.speaker, '$.user_id') = ?)"
            ));
            params.push(speaker_id.to_owned().into());
            params.push(speaker_id.to_owned().into());
        }
    }
    if let Some(speaker_query) = request
        .speaker_query
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty())
    {
        let pattern = like_contains(speaker_query);
        conditions.push(format!(
            "{subtitle_alias}.speaker IS NOT NULL AND json_valid({subtitle_alias}.speaker)
             AND (LOWER(COALESCE(json_extract({subtitle_alias}.speaker, '$.display_name'), '')) LIKE LOWER(?) ESCAPE '\\'
                  OR LOWER(COALESCE(json_extract({subtitle_alias}.speaker, '$.user_id'), '')) LIKE LOWER(?) ESCAPE '\\')"
        ));
        params.push(pattern.clone().into());
        params.push(pattern.into());
    }
    if let Some(from) = request
        .from
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty())
    {
        conditions.push(format!("{subtitle_alias}.created_at >= ?"));
        params.push(from.to_owned().into());
    }
    if let Some(to) = request
        .to
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty())
    {
        conditions.push(format!("{subtitle_alias}.created_at <= ?"));
        params.push(to.to_owned().into());
    }
}

fn parse_search_tokens(query: &str) -> ParsedQuery {
    let mut parsed = ParsedQuery::default();
    let mut chars = query.chars().peekable();
    while let Some(&ch) = chars.peek() {
        if ch.is_whitespace() {
            chars.next();
            continue;
        }
        let mut excluded = false;
        if ch == '-' {
            chars.next();
            if chars.peek().is_none_or(|c| c.is_whitespace()) {
                continue;
            }
            excluded = true;
        }
        let token = if chars.peek() == Some(&'"') {
            chars.next();
            let mut phrase = String::new();
            for c in chars.by_ref() {
                if c == '"' {
                    break;
                }
                phrase.push(c);
            }
            phrase
        } else {
            let mut word = String::new();
            while let Some(&c) = chars.peek() {
                if c.is_whitespace() {
                    break;
                }
                word.push(c);
                chars.next();
            }
            word
        };
        let trimmed = token.trim();
        if trimmed.is_empty() {
            continue;
        }
        if excluded {
            parsed.excluded.push(trimmed.to_owned());
        } else {
            parsed.positive.push(trimmed.to_owned());
        }
    }
    parsed
}

fn like_contains(value: &str) -> String {
    format!("%{}%", escape_like(value))
}

fn escape_like(value: &str) -> String {
    value
        .replace('\\', "\\\\")
        .replace('%', "\\%")
        .replace('_', "\\_")
}
