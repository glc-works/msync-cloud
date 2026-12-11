use std::collections::HashMap;
use std::sync::RwLock;
use std::time::{SystemTime, UNIX_EPOCH};

use uuid::Uuid;

use crate::models::{
    CatalogStatsResponse, CommentRecord, PostCommentRequest, RateRequest, ReviewRecord,
    WireExternalIds, WorkResolveRequest, WorkSummary,
};
use crate::normalize::{normalize_text, trigram_similarity};
use crate::pg_store::PgCatalogStore;

#[derive(Debug, Clone)]
struct RatingEntry {
    author_handle: String,
    stars: u8,
    review: Option<String>,
    updated_at_ms: i64,
}

#[derive(Debug, Clone)]
struct WorkRecord {
    work_id: String,
    canonical_title: String,
    normalized_title: String,
    normalized_author: Option<String>,
    external_ids: WireExternalIds,
    aliases: Vec<String>,
    ratings: HashMap<String, RatingEntry>,
    comments: Vec<CommentRecord>,
}

pub struct CatalogStore {
    works: RwLock<HashMap<String, WorkRecord>>,
}

impl Default for CatalogStore {
    fn default() -> Self {
        Self::new()
    }
}

impl CatalogStore {
    pub fn new() -> Self {
        Self {
            works: RwLock::new(HashMap::new()),
        }
    }

    pub fn resolve_or_create(
        &self,
        req: WorkResolveRequest,
        viewer_sub: Option<&str>,
    ) -> WorkSummary {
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
        let incoming_ids = req.fingerprint.external_ids.clone().unwrap_or_default();

        let mut guard = self.works.write().expect("catalog lock");

        let matched_id = guard
            .values()
            .find(|w| external_ids_match(&w.external_ids, &incoming_ids))
            .map(|w| w.work_id.clone())
            .or_else(|| {
                guard
                    .values()
                    .find(|w| {
                        w.normalized_title == norm_title
                            || w.aliases.iter().any(|a| a == &norm_title)
                    })
                    .map(|w| w.work_id.clone())
            })
            .or_else(|| {
                let mut best: Option<(String, f64)> = None;
                for w in guard.values() {
                    let sim = trigram_similarity(&w.normalized_title, &norm_title);
                    let same_author = norm_author.is_some() && w.normalized_author == norm_author;
                    let threshold = if same_author { 0.72 } else { 0.84 };
                    if sim >= threshold && best.as_ref().is_none_or(|b| sim > b.1) {
                        best = Some((w.work_id.clone(), sim));
                    }
                }
                best.map(|b| b.0)
            });

        if let Some(work_id) = matched_id {
            let record = guard.get_mut(&work_id).expect("matched work exists");
            merge_external_ids(&mut record.external_ids, &incoming_ids);
            if !norm_title.is_empty()
                && record.normalized_title != norm_title
                && !record.aliases.contains(&norm_title)
            {
                record.aliases.push(norm_title);
            }
            return summarize(record, viewer_sub);
        }

        let work_id = format!("wrk_{}", Uuid::new_v4().simple());
        let record = WorkRecord {
            work_id: work_id.clone(),
            canonical_title: req.title.trim().to_string(),
            normalized_title: norm_title,
            normalized_author: norm_author,
            external_ids: incoming_ids,
            aliases: Vec::new(),
            ratings: HashMap::new(),
            comments: Vec::new(),
        };
        let summary = summarize(&record, viewer_sub);
        guard.insert(work_id, record);
        summary
    }

    pub fn list_works(&self, query: Option<&str>, viewer_sub: Option<&str>) -> Vec<WorkSummary> {
        let guard = self.works.read().expect("catalog lock");
        let norm_q = query.map(normalize_text).filter(|q| !q.is_empty());
        let mut results: Vec<(f64, WorkSummary)> = guard
            .values()
            .filter_map(|w| {
                let score = match &norm_q {
                    None => 1.0,
                    Some(q) => {
                        if w.normalized_title.contains(q) || w.aliases.iter().any(|a| a.contains(q))
                        {
                            1.0
                        } else {
                            let sim = trigram_similarity(&w.normalized_title, q);
                            if sim >= 0.35 {
                                sim
                            } else {
                                return None;
                            }
                        }
                    }
                };
                Some((score, summarize(w, viewer_sub)))
            })
            .collect();
        results.sort_by(|a, b| {
            b.0.partial_cmp(&a.0)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| b.1.rating_count.cmp(&a.1.rating_count))
        });
        results.into_iter().take(50).map(|(_, s)| s).collect()
    }

    pub fn get_work(&self, work_id: &str, viewer_sub: Option<&str>) -> Option<WorkSummary> {
        let guard = self.works.read().expect("catalog lock");
        guard.get(work_id).map(|w| summarize(w, viewer_sub))
    }

    pub fn rate_work(
        &self,
        work_id: &str,
        user_sub: &str,
        author_handle: &str,
        req: RateRequest,
    ) -> Option<WorkSummary> {
        let stars = req.stars.clamp(1, 5);
        let review = req
            .review
            .map(|r| r.trim().chars().take(2000).collect::<String>())
            .filter(|r| !r.is_empty());
        let mut guard = self.works.write().expect("catalog lock");
        let record = guard.get_mut(work_id)?;
        record.ratings.insert(
            user_sub.to_string(),
            RatingEntry {
                author_handle: author_handle.to_string(),
                stars,
                review,
                updated_at_ms: now_ms(),
            },
        );
        Some(summarize(record, Some(user_sub)))
    }

    pub fn list_reviews(&self, work_id: &str) -> Option<Vec<ReviewRecord>> {
        let guard = self.works.read().expect("catalog lock");
        let record = guard.get(work_id)?;
        let mut list: Vec<ReviewRecord> = record
            .ratings
            .values()
            .filter_map(|r| {
                let text = r.review.as_ref()?.trim();
                if text.is_empty() {
                    return None;
                }
                Some(ReviewRecord {
                    work_id: work_id.to_string(),
                    author_handle: r.author_handle.clone(),
                    stars: r.stars,
                    review: text.to_string(),
                    updated_at_ms: r.updated_at_ms,
                })
            })
            .collect();
        list.sort_by_key(|a| std::cmp::Reverse(a.updated_at_ms));
        Some(list)
    }

    pub fn list_comments(&self, work_id: &str, chapter: Option<f64>) -> Option<Vec<CommentRecord>> {
        let guard = self.works.read().expect("catalog lock");
        let record = guard.get(work_id)?;
        let mut list: Vec<CommentRecord> = record
            .comments
            .iter()
            .filter(|c| match chapter {
                None => true,
                Some(ch) => c.chapter_number.is_some_and(|cn| (cn - ch).abs() < 0.001),
            })
            .cloned()
            .collect();
        list.sort_by_key(|a| std::cmp::Reverse(a.created_at_ms));
        Some(list)
    }

    pub fn add_comment(
        &self,
        work_id: &str,
        author_handle: &str,
        req: PostCommentRequest,
    ) -> Option<CommentRecord> {
        let clean_body = req.body.trim();
        if clean_body.is_empty() {
            return None;
        }
        let mut guard = self.works.write().expect("catalog lock");
        let record = guard.get_mut(work_id)?;
        let comment = CommentRecord {
            id: format!("cmt_{}", Uuid::new_v4().simple()),
            work_id: work_id.to_string(),
            chapter_number: req.chapter_number,
            author_handle: author_handle.to_string(),
            body: clean_body.chars().take(2000).collect(),
            is_spoiler: req.is_spoiler,
            created_at_ms: now_ms(),
        };
        record.comments.push(comment.clone());
        Some(comment)
    }

    pub fn stats(&self) -> CatalogStatsResponse {
        let guard = self.works.read().expect("catalog lock");
        let work_count = guard.len();
        let rating_count: usize = guard.values().map(|w| w.ratings.len()).sum();
        let comment_count: usize = guard.values().map(|w| w.comments.len()).sum();
        CatalogStatsResponse {
            work_count,
            rating_count,
            comment_count,
            storage_backend: "memory".to_string(),
        }
    }
}

pub enum CatalogBackend {
    Memory(CatalogStore),
    Postgres(PgCatalogStore),
}

impl CatalogBackend {
    pub fn memory() -> Self {
        Self::Memory(CatalogStore::new())
    }

    pub fn postgres(pg: PgCatalogStore) -> Self {
        Self::Postgres(pg)
    }

    pub async fn resolve_or_create(
        &self,
        req: WorkResolveRequest,
        viewer_sub: Option<&str>,
    ) -> Result<WorkSummary, sqlx::Error> {
        match self {
            Self::Memory(s) => Ok(s.resolve_or_create(req, viewer_sub)),
            Self::Postgres(pg) => pg.resolve_or_create(req, viewer_sub).await,
        }
    }

    pub async fn list_works(
        &self,
        query: Option<&str>,
        viewer_sub: Option<&str>,
    ) -> Result<Vec<WorkSummary>, sqlx::Error> {
        match self {
            Self::Memory(s) => Ok(s.list_works(query, viewer_sub)),
            Self::Postgres(pg) => pg.list_works(query, viewer_sub).await,
        }
    }

    pub async fn get_work(
        &self,
        work_id: &str,
        viewer_sub: Option<&str>,
    ) -> Result<Option<WorkSummary>, sqlx::Error> {
        match self {
            Self::Memory(s) => Ok(s.get_work(work_id, viewer_sub)),
            Self::Postgres(pg) => pg.get_work(work_id, viewer_sub).await,
        }
    }

    pub async fn rate_work(
        &self,
        work_id: &str,
        user_sub: &str,
        author_handle: &str,
        req: RateRequest,
    ) -> Result<Option<WorkSummary>, sqlx::Error> {
        match self {
            Self::Memory(s) => Ok(s.rate_work(work_id, user_sub, author_handle, req)),
            Self::Postgres(pg) => pg.rate_work(work_id, user_sub, author_handle, req).await,
        }
    }

    pub async fn list_reviews(
        &self,
        work_id: &str,
    ) -> Result<Option<Vec<ReviewRecord>>, sqlx::Error> {
        match self {
            Self::Memory(s) => Ok(s.list_reviews(work_id)),
            Self::Postgres(pg) => pg.list_reviews(work_id).await,
        }
    }

    pub async fn list_comments(
        &self,
        work_id: &str,
        chapter: Option<f64>,
    ) -> Result<Option<Vec<CommentRecord>>, sqlx::Error> {
        match self {
            Self::Memory(s) => Ok(s.list_comments(work_id, chapter)),
            Self::Postgres(pg) => pg.list_comments(work_id, chapter).await,
        }
    }

    pub async fn add_comment(
        &self,
        work_id: &str,
        user_sub: &str,
        author_handle: &str,
        req: PostCommentRequest,
    ) -> Result<Option<CommentRecord>, sqlx::Error> {
        match self {
            Self::Memory(s) => Ok(s.add_comment(work_id, author_handle, req)),
            Self::Postgres(pg) => pg.add_comment(work_id, user_sub, author_handle, req).await,
        }
    }

    pub async fn stats(&self) -> Result<CatalogStatsResponse, sqlx::Error> {
        match self {
            Self::Memory(s) => Ok(s.stats()),
            Self::Postgres(pg) => pg.stats().await,
        }
    }
}

fn external_ids_match(a: &WireExternalIds, b: &WireExternalIds) -> bool {
    (a.mal.is_some() && a.mal == b.mal)
        || (a.anilist.is_some() && a.anilist == b.anilist)
        || (a.kitsu.is_some() && a.kitsu == b.kitsu)
        || (a.mangadex.is_some() && a.mangadex == b.mangadex)
        || (a.mangaupdates.is_some() && a.mangaupdates == b.mangaupdates)
}

fn merge_external_ids(target: &mut WireExternalIds, incoming: &WireExternalIds) {
    if target.mal.is_none() {
        target.mal = incoming.mal;
    }
    if target.anilist.is_none() {
        target.anilist = incoming.anilist;
    }
    if target.kitsu.is_none() {
        target.kitsu = incoming.kitsu;
    }
    if target.mangadex.is_none() {
        target.mangadex = incoming.mangadex.clone();
    }
    if target.mangaupdates.is_none() {
        target.mangaupdates = incoming.mangaupdates.clone();
    }
}

fn summarize(record: &WorkRecord, viewer_sub: Option<&str>) -> WorkSummary {
    let rating_count = record.ratings.len();
    let average_rating = if rating_count == 0 {
        0.0
    } else {
        let sum: u64 = record.ratings.values().map(|r| r.stars as u64).sum();
        ((sum as f64 / rating_count as f64) * 10.0).round() / 10.0
    };
    let user_rating = viewer_sub.and_then(|sub| record.ratings.get(sub).map(|r| r.stars));
    WorkSummary {
        work_id: record.work_id.clone(),
        canonical_title: record.canonical_title.clone(),
        average_rating,
        rating_count,
        comment_count: record.comments.len(),
        user_rating,
    }
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}
