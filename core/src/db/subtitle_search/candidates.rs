//! Candidate SQL builders for filter-only, FTS5, short-gram, and mixed subtitle search.

use rusqlite::params_from_iter;
use rusqlite::types::Value as SqlValue;

use super::query::{like_contains, push_subtitle_filters};
use super::{SubtitleMatchField, SubtitleSearchRequest, SubtitleSearchSort};
use crate::db::Database;
use crate::error::AppResult;

impl Database {
    pub(super) fn search_filter_only_candidates(
        &self,
        request: &SubtitleSearchRequest,
        excluded: &[String],
    ) -> AppResult<Vec<(i64, i64)>> {
        let (sql, params) = build_filter_only_subtitle_query(request, excluded);
        let mut statement = self.conn.prepare(&sql)?;
        let candidates = statement
            .query_map(params_from_iter(params), |row| {
                Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(candidates)
    }

    pub(super) fn search_fts_subtitle_candidates(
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

    pub(super) fn search_short_subtitle_candidates(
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

    pub(super) fn search_mixed_subtitle_candidates(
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
    pub(in crate::db) fn explain_subtitle_search_query_plan(
        &self,
        request: &SubtitleSearchRequest,
    ) -> AppResult<Vec<String>> {
        use super::query::{FTS_MIN_QUERY_CHARS, normalize_short_terms, parse_search_tokens};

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
        let (sql, params) = if long_terms.is_empty() && short_terms.is_empty() {
            build_filter_only_subtitle_query(request, &parsed.excluded)
        } else if long_terms.is_empty() && !short_terms.is_empty() {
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

fn build_filter_only_subtitle_query(
    request: &SubtitleSearchRequest,
    excluded: &[String],
) -> (String, Vec<SqlValue>) {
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
    (sql, params)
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
