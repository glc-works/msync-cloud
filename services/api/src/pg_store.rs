use sqlx::{PgPool, Row};
use uuid::Uuid;

use crate::models::{
    CatalogStatsResponse, CommentRecord, PostCommentRequest, RateRequest, ReviewRecord,
    WorkResolveRequest, WorkSummary,
};
use crate::normalize::normalize_text;

const MIGRATION_0001: &str = include_str!("../migrations/0001_initial_catalog_social.sql");

#[derive(Clone)]
pub struct PgCatalogStore {
    pool: PgPool,
}

impl PgCatalogStore {
    pub async fn connect(database_url: &str) -> Result<Self, sqlx::Error> {
        let pool = PgPool::connect(database_url).await?;
        sqlx::raw_sql(MIGRATION_0001).execute(&pool).await?;
        Ok(Self { pool })
    }

    pub async fn resolve_or_create(
        &self,
        req: WorkResolveRequest,
        viewer_sub: Option<&str>,
    ) -> Result<WorkSummary, sqlx::Error> {
        let mut last_err = None;
        for attempt in 0..2 {
            match self.resolve_or_create_tx(&req).await {
                Ok(work_id) => {
                    return self
                        .get_work(&work_id, viewer_sub)
                        .await?
                        .ok_or(sqlx::Error::RowNotFound);
                }
                Err(err) if attempt == 0 && is_unique_violation(&err) => {
                    last_err = Some(err);
                }
                Err(err) => return Err(err),
            }
        }
        Err(last_err.unwrap_or(sqlx::Error::RowNotFound))
    }

    async fn resolve_or_create_tx(&self, req: &WorkResolveRequest) -> Result<String, sqlx::Error> {
        let norm_title = if req.fingerprint.normalized_title.trim().is_empty() {
            normalize_text(&req.title)
        } else {
            normalize_text(&req.fingerprint.normalized_title)
        };
        let norm_author = req
            .fingerprint
            .normalized_author
            .as_deref()
            .or(req.author.as_deref())
            .map(normalize_text)
            .filter(|s| !s.is_empty());
        let incoming = req.fingerprint.external_ids.clone().unwrap_or_default();

        let mut tx = self.pool.begin().await?;

        // 1. Exact external tracker ID match
        let matched_by_id: Option<String> = sqlx::query_scalar(
            r#"
            SELECT work_id FROM canonical_works
            WHERE ($1::BIGINT IS NOT NULL AND mal_id = $1)
               OR ($2::BIGINT IS NOT NULL AND anilist_id = $2)
               OR ($3::BIGINT IS NOT NULL AND kitsu_id = $3)
               OR ($4::TEXT IS NOT NULL AND mangadex_id = $4)
               OR ($5::TEXT IS NOT NULL AND mangaupdates_id = $5)
            LIMIT 1
            "#,
        )
        .bind(incoming.mal)
        .bind(incoming.anilist)
        .bind(incoming.kitsu)
        .bind(incoming.mangadex.as_deref())
        .bind(incoming.mangaupdates.as_deref())
        .fetch_optional(&mut *tx)
        .await?;

        // 2. Exact normalized title or alias match
        let matched_by_exact = if matched_by_id.is_some() {
            matched_by_id
        } else {
            sqlx::query_scalar(
                r#"
                SELECT work_id FROM canonical_works WHERE normalized_title = $1
                UNION
                SELECT work_id FROM work_aliases WHERE normalized_alias = $1
                LIMIT 1
                "#,
            )
            .bind(&norm_title)
            .fetch_optional(&mut *tx)
            .await?
        };

        // 3. pg_trgm similarity match (>= 0.84, or >= 0.72 with matching author)
        let matched_id = if matched_by_exact.is_some() {
            matched_by_exact
        } else {
            sqlx::query_scalar(
                r#"
                SELECT work_id
                FROM canonical_works
                WHERE normalized_title % $1
                  AND similarity(normalized_title, $1) >= CASE
                    WHEN $2::TEXT IS NOT NULL AND normalized_author = $2 THEN 0.72
                    ELSE 0.84
                END
                ORDER BY similarity(normalized_title, $1) DESC
                LIMIT 1
                "#,
            )
            .bind(&norm_title)
            .bind(norm_author.as_deref())
            .fetch_optional(&mut *tx)
            .await?
        };

        let now = now_ms();
        let work_id = if let Some(existing_id) = matched_id {
            sqlx::query(
                r#"
                UPDATE canonical_works
                SET mal_id = COALESCE(mal_id, $2),
                    anilist_id = COALESCE(anilist_id, $3),
                    kitsu_id = COALESCE(kitsu_id, $4),
                    mangadex_id = COALESCE(mangadex_id, $5),
                    mangaupdates_id = COALESCE(mangaupdates_id, $6),
                    updated_at_ms = $7
                WHERE work_id = $1
                "#,
            )
            .bind(&existing_id)
            .bind(incoming.mal)
            .bind(incoming.anilist)
            .bind(incoming.kitsu)
            .bind(incoming.mangadex.as_deref())
            .bind(incoming.mangaupdates.as_deref())
            .bind(now)
            .execute(&mut *tx)
            .await?;

            if !norm_title.is_empty() {
                sqlx::query(
                    r#"
                    INSERT INTO work_aliases (work_id, normalized_alias, raw_title)
                    VALUES ($1, $2, $3)
                    ON CONFLICT (work_id, normalized_alias) DO NOTHING
                    "#,
                )
                .bind(&existing_id)
                .bind(&norm_title)
                .bind(req.title.trim())
                .execute(&mut *tx)
                .await?;
            }
            existing_id
        } else {
            let new_id = format!("wrk_{}", Uuid::new_v4().simple());
            let tags: Vec<String> = req.fingerprint.canonical_tags.clone().unwrap_or_default();
            sqlx::query(
                r#"
                INSERT INTO canonical_works (
                    work_id, canonical_title, normalized_title, normalized_author,
                    mal_id, anilist_id, kitsu_id, mangadex_id, mangaupdates_id,
                    canonical_tags, created_at_ms, updated_at_ms
                )
                VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $11)
                "#,
            )
            .bind(&new_id)
            .bind(req.title.trim())
            .bind(&norm_title)
            .bind(norm_author.as_deref())
            .bind(incoming.mal)
            .bind(incoming.anilist)
            .bind(incoming.kitsu)
            .bind(incoming.mangadex.as_deref())
            .bind(incoming.mangaupdates.as_deref())
            .bind(&tags)
            .bind(now)
            .execute(&mut *tx)
            .await?;
            new_id
        };

        tx.commit().await?;
        Ok(work_id)
    }

    pub async fn list_works(
        &self,
        query: Option<&str>,
        viewer_sub: Option<&str>,
    ) -> Result<Vec<WorkSummary>, sqlx::Error> {
        let norm_q = query.map(normalize_text).filter(|q| !q.is_empty());
        let rows = if let Some(q) = norm_q {
            sqlx::query(
                r#"
                SELECT
                    w.work_id,
                    w.canonical_title,
                    COALESCE(ROUND(AVG(r.stars)::numeric, 1)::float8, 0.0) AS average_rating,
                    COUNT(DISTINCT r.user_sub)::bigint AS rating_count,
                    (SELECT COUNT(*)::bigint FROM work_comments c WHERE c.work_id = w.work_id) AS comment_count,
                    (SELECT r2.stars FROM work_ratings r2 WHERE r2.work_id = w.work_id AND r2.user_sub = $2) AS user_rating
                FROM canonical_works w
                LEFT JOIN work_ratings r ON r.work_id = w.work_id
                WHERE w.normalized_title LIKE '%' || $1 || '%'
                   OR (w.normalized_title % $1 AND similarity(w.normalized_title, $1) >= 0.35)
                   OR EXISTS (
                       SELECT 1 FROM work_aliases a
                       WHERE a.work_id = w.work_id AND a.normalized_alias LIKE '%' || $1 || '%'
                   )
                GROUP BY w.work_id, w.canonical_title
                ORDER BY similarity(w.normalized_title, $1) DESC, rating_count DESC
                LIMIT 50
                "#,
            )
            .bind(&q)
            .bind(viewer_sub)
            .fetch_all(&self.pool)
            .await?
        } else {
            sqlx::query(
                r#"
                SELECT
                    w.work_id,
                    w.canonical_title,
                    COALESCE(ROUND(AVG(r.stars)::numeric, 1)::float8, 0.0) AS average_rating,
                    COUNT(DISTINCT r.user_sub)::bigint AS rating_count,
                    (SELECT COUNT(*)::bigint FROM work_comments c WHERE c.work_id = w.work_id) AS comment_count,
                    (SELECT r2.stars FROM work_ratings r2 WHERE r2.work_id = w.work_id AND r2.user_sub = $1) AS user_rating
                FROM canonical_works w
                LEFT JOIN work_ratings r ON r.work_id = w.work_id
                GROUP BY w.work_id, w.canonical_title
                ORDER BY rating_count DESC, w.updated_at_ms DESC
                LIMIT 50
                "#,
            )
            .bind(viewer_sub)
            .fetch_all(&self.pool)
            .await?
        };

        Ok(rows.into_iter().map(row_to_summary).collect())
    }

    pub async fn get_work(
        &self,
        work_id: &str,
        viewer_sub: Option<&str>,
    ) -> Result<Option<WorkSummary>, sqlx::Error> {
        let row = sqlx::query(
            r#"
            SELECT
                w.work_id,
                w.canonical_title,
                COALESCE(ROUND(AVG(r.stars)::numeric, 1)::float8, 0.0) AS average_rating,
                COUNT(DISTINCT r.user_sub)::bigint AS rating_count,
                (SELECT COUNT(*)::bigint FROM work_comments c WHERE c.work_id = w.work_id) AS comment_count,
                (SELECT r2.stars FROM work_ratings r2 WHERE r2.work_id = w.work_id AND r2.user_sub = $2) AS user_rating
            FROM canonical_works w
            LEFT JOIN work_ratings r ON r.work_id = w.work_id
            WHERE w.work_id = $1
            GROUP BY w.work_id, w.canonical_title
            "#,
        )
        .bind(work_id)
        .bind(viewer_sub)
        .fetch_optional(&self.pool)
        .await?;

        Ok(row.map(row_to_summary))
    }

    pub async fn rate_work(
        &self,
        work_id: &str,
        user_sub: &str,
        author_handle: &str,
        req: RateRequest,
    ) -> Result<Option<WorkSummary>, sqlx::Error> {
        let exists: bool =
            sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM canonical_works WHERE work_id = $1)")
                .bind(work_id)
                .fetch_one(&self.pool)
                .await?;
        if !exists {
            return Ok(None);
        }

        let stars = req.stars.clamp(1, 5) as i16;
        let review = req
            .review
            .map(|r| r.trim().chars().take(2000).collect::<String>())
            .filter(|r| !r.is_empty());

        sqlx::query(
            r#"
            INSERT INTO work_ratings (work_id, user_sub, author_handle, stars, review, updated_at_ms)
            VALUES ($1, $2, $3, $4, $5, $6)
            ON CONFLICT (work_id, user_sub)
            DO UPDATE SET author_handle = EXCLUDED.author_handle, stars = EXCLUDED.stars, review = EXCLUDED.review, updated_at_ms = EXCLUDED.updated_at_ms
            "#,
        )
        .bind(work_id)
        .bind(user_sub)
        .bind(author_handle)
        .bind(stars)
        .bind(review.as_deref())
        .bind(now_ms())
        .execute(&self.pool)
        .await?;

        self.get_work(work_id, Some(user_sub)).await
    }

    pub async fn list_reviews(
        &self,
        work_id: &str,
    ) -> Result<Option<Vec<ReviewRecord>>, sqlx::Error> {
        let exists: bool =
            sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM canonical_works WHERE work_id = $1)")
                .bind(work_id)
                .fetch_one(&self.pool)
                .await?;
        if !exists {
            return Ok(None);
        }
        let rows = sqlx::query(
            r#"
            SELECT work_id, user_sub, author_handle, stars, review, updated_at_ms
            FROM work_ratings
            WHERE work_id = $1 AND review IS NOT NULL AND review <> ''
            ORDER BY updated_at_ms DESC
            LIMIT 50
            "#,
        )
        .bind(work_id)
        .fetch_all(&self.pool)
        .await?;

        let list = rows
            .into_iter()
            .map(|r| {
                let sub: String = r.get("user_sub");
                let stored_handle: String = r.get("author_handle");
                let handle = if stored_handle.trim().is_empty() {
                    let prefix: String = sub.chars().take(8).collect();
                    format!("reader_{prefix}")
                } else {
                    stored_handle
                };
                let stars: i16 = r.get("stars");
                ReviewRecord {
                    work_id: r.get("work_id"),
                    author_handle: handle,
                    stars: stars.clamp(1, 5) as u8,
                    review: r.get("review"),
                    updated_at_ms: r.get("updated_at_ms"),
                }
            })
            .collect();
        Ok(Some(list))
    }

    pub async fn list_comments(
        &self,
        work_id: &str,
        chapter: Option<f64>,
    ) -> Result<Option<Vec<CommentRecord>>, sqlx::Error> {
        let exists: bool =
            sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM canonical_works WHERE work_id = $1)")
                .bind(work_id)
                .fetch_one(&self.pool)
                .await?;
        if !exists {
            return Ok(None);
        }

        let rows = if let Some(ch) = chapter {
            sqlx::query(
                r#"
                SELECT id, work_id, chapter_number, author_handle, body, is_spoiler, created_at_ms
                FROM work_comments
                WHERE work_id = $1
                  AND chapter_number BETWEEN ($2 - 0.001) AND ($2 + 0.001)
                ORDER BY created_at_ms DESC
                LIMIT 100
                "#,
            )
            .bind(work_id)
            .bind(ch)
            .fetch_all(&self.pool)
            .await?
        } else {
            sqlx::query(
                r#"
                SELECT id, work_id, chapter_number, author_handle, body, is_spoiler, created_at_ms
                FROM work_comments
                WHERE work_id = $1
                ORDER BY created_at_ms DESC
                LIMIT 100
                "#,
            )
            .bind(work_id)
            .fetch_all(&self.pool)
            .await?
        };

        let list = rows
            .into_iter()
            .map(|r| CommentRecord {
                id: r.get("id"),
                work_id: r.get("work_id"),
                chapter_number: r.get("chapter_number"),
                author_handle: r.get("author_handle"),
                body: r.get("body"),
                is_spoiler: r.get("is_spoiler"),
                created_at_ms: r.get("created_at_ms"),
            })
            .collect();
        Ok(Some(list))
    }

    pub async fn add_comment(
        &self,
        work_id: &str,
        user_sub: &str,
        author_handle: &str,
        req: PostCommentRequest,
    ) -> Result<Option<CommentRecord>, sqlx::Error> {
        let clean_body = req.body.trim();
        if clean_body.is_empty() {
            return Ok(None);
        }
        let exists: bool =
            sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM canonical_works WHERE work_id = $1)")
                .bind(work_id)
                .fetch_one(&self.pool)
                .await?;
        if !exists {
            return Ok(None);
        }

        let id = format!("cmt_{}", Uuid::new_v4().simple());
        let body: String = clean_body.chars().take(2000).collect();
        let created = now_ms();
        sqlx::query(
            r#"
            INSERT INTO work_comments (
                id, work_id, chapter_number, user_sub, author_handle, body, is_spoiler, created_at_ms
            )
            VALUES ($1, $2, $3, $4, $5, $6, $7, $8)
            "#,
        )
        .bind(&id)
        .bind(work_id)
        .bind(req.chapter_number)
        .bind(user_sub)
        .bind(author_handle)
        .bind(&body)
        .bind(req.is_spoiler)
        .bind(created)
        .execute(&self.pool)
        .await?;

        Ok(Some(CommentRecord {
            id,
            work_id: work_id.to_string(),
            chapter_number: req.chapter_number,
            author_handle: author_handle.to_string(),
            body,
            is_spoiler: req.is_spoiler,
            created_at_ms: created,
        }))
    }

    pub async fn stats(&self) -> Result<CatalogStatsResponse, sqlx::Error> {
        let work_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM canonical_works")
            .fetch_one(&self.pool)
            .await?;
        let rating_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM work_ratings")
            .fetch_one(&self.pool)
            .await?;
        let comment_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM work_comments")
            .fetch_one(&self.pool)
            .await?;
        Ok(CatalogStatsResponse {
            work_count: work_count.max(0) as usize,
            rating_count: rating_count.max(0) as usize,
            comment_count: comment_count.max(0) as usize,
            storage_backend: "postgres".to_string(),
        })
    }
}

fn row_to_summary(row: sqlx::postgres::PgRow) -> WorkSummary {
    let rating_count: i64 = row.get("rating_count");
    let comment_count: i64 = row.get("comment_count");
    let user_rating: Option<i16> = row.get("user_rating");
    WorkSummary {
        work_id: row.get("work_id"),
        canonical_title: row.get("canonical_title"),
        average_rating: row.get("average_rating"),
        rating_count: rating_count.max(0) as usize,
        comment_count: comment_count.max(0) as usize,
        user_rating: user_rating.map(|s| s.clamp(1, 5) as u8),
    }
}

fn is_unique_violation(err: &sqlx::Error) -> bool {
    match err {
        sqlx::Error::Database(db_err) => db_err.code().as_deref() == Some("23505"),
        _ => false,
    }
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

#[cfg(test)]
mod pg_tests {
    use super::*;
    use crate::models::{CanonicalWorkFingerprint, WireExternalIds};

    #[tokio::test]
    async fn pg_store_end_to_end_resolve_rate_author_handle_and_chapter_comments() {
        let Ok(url) = std::env::var("TEST_DATABASE_URL") else {
            return;
        };
        let store = PgCatalogStore::connect(&url)
            .await
            .expect("connect test postgres");

        // Resolve same work via MAL ID + edition suffix, ensure deduplication & idempotency
        let w1 = store
            .resolve_or_create(
                WorkResolveRequest {
                    title: "Solo Leveling (Official)".into(),
                    author: Some("Chugong".into()),
                    fingerprint: CanonicalWorkFingerprint {
                        normalized_title: "solo leveling official".into(),
                        normalized_author: Some("chugong".into()),
                        external_ids: Some(WireExternalIds {
                            mal: Some(121496),
                            ..Default::default()
                        }),
                        canonical_tags: Some(vec!["action".into()]),
                    },
                },
                None,
            )
            .await
            .expect("resolve w1");

        let w2 = store
            .resolve_or_create(
                WorkResolveRequest {
                    title: "Solo Leveling".into(),
                    author: Some("Chugong".into()),
                    fingerprint: CanonicalWorkFingerprint {
                        normalized_title: "solo leveling".into(),
                        normalized_author: Some("chugong".into()),
                        external_ids: Some(WireExternalIds {
                            mal: Some(121496),
                            anilist: Some(105398),
                            ..Default::default()
                        }),
                        canonical_tags: None,
                    },
                },
                None,
            )
            .await
            .expect("resolve w2");
        assert_eq!(w1.work_id, w2.work_id);

        // Rating must persist and return real author_handle
        let rated = store
            .rate_work(
                &w1.work_id,
                "user-sub-1",
                "galih_reader",
                RateRequest {
                    stars: 5,
                    review: Some("Masterpiece!".into()),
                },
            )
            .await
            .expect("rate")
            .expect("work exists");
        assert_eq!(rated.rating_count, 1);

        let reviews = store
            .list_reviews(&w1.work_id)
            .await
            .expect("reviews")
            .expect("work exists");
        assert_eq!(reviews.len(), 1);
        assert_eq!(reviews[0].author_handle, "galih_reader");

        // Comments must support chapter BETWEEN filtering
        store
            .add_comment(
                &w1.work_id,
                "user-sub-1",
                "galih_reader",
                PostCommentRequest {
                    chapter_number: Some(45.5),
                    body: "Arise!".into(),
                    is_spoiler: true,
                },
            )
            .await
            .expect("comment")
            .expect("work exists");

        let filtered = store
            .list_comments(&w1.work_id, Some(45.5))
            .await
            .expect("list comments")
            .expect("work exists");
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].body, "Arise!");

        let empty = store
            .list_comments(&w1.work_id, Some(99.0))
            .await
            .expect("list empty")
            .expect("work exists");
        assert!(empty.is_empty());

        // Search via pg_trgm % operator
        let listed = store
            .list_works(Some("Solo Leveling"), Some("user-sub-1"))
            .await
            .expect("list works");
        assert!(listed.iter().any(|w| w.work_id == w1.work_id));
    }
}
