use std::sync::Arc;

use axum::{
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode},
    routing::{get, post, put},
    Json, Router,
};
use serde::Deserialize;
use tower_http::cors::{Any, CorsLayer};

use crate::models::{
    CommentRecord, CommentsResponse, PostCommentRequest, RateRequest, WorkListResponse,
    WorkResolveRequest, WorkSummary,
};
use crate::store::CatalogStore;

#[derive(Clone)]
pub struct AppState {
    pub store: Arc<CatalogStore>,
}

#[derive(Debug, Deserialize)]
pub struct ListWorksQuery {
    pub q: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct ListCommentsQuery {
    pub chapter: Option<f64>,
}

pub fn build_router(state: AppState) -> Router {
    let cors = CorsLayer::new()
        .allow_origin(Any)
        .allow_methods(Any)
        .allow_headers(Any);

    Router::new()
        .route("/health", get(health))
        .route("/v1/works", get(list_works))
        .route("/v1/works/resolve", post(resolve_work))
        .route("/v1/works/{work_id}", get(get_work))
        .route("/v1/works/{work_id}/rating", put(rate_work))
        .route(
            "/v1/works/{work_id}/comments",
            get(list_comments).post(post_comment),
        )
        .layer(cors)
        .with_state(state)
}

async fn health() -> Json<serde_json::Value> {
    Json(serde_json::json!({
        "status": "ok",
        "service": "msync-cloud-api",
        "hostsChapters": false
    }))
}

async fn list_works(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<ListWorksQuery>,
) -> Json<WorkListResponse> {
    let viewer = extract_actor_sub(&headers);
    let works = state
        .store
        .list_works(query.q.as_deref(), viewer.as_deref());
    Json(WorkListResponse { works })
}

async fn resolve_work(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<WorkResolveRequest>,
) -> Result<Json<WorkSummary>, StatusCode> {
    if req.title.trim().is_empty() {
        return Err(StatusCode::BAD_REQUEST);
    }
    let viewer = extract_actor_sub(&headers);
    let summary = state.store.resolve_or_create(req, viewer.as_deref());
    Ok(Json(summary))
}

async fn get_work(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(work_id): Path<String>,
) -> Result<Json<WorkSummary>, StatusCode> {
    let viewer = extract_actor_sub(&headers);
    state
        .store
        .get_work(&work_id, viewer.as_deref())
        .map(Json)
        .ok_or(StatusCode::NOT_FOUND)
}

async fn rate_work(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(work_id): Path<String>,
    Json(req): Json<RateRequest>,
) -> Result<Json<WorkSummary>, StatusCode> {
    let user_sub = extract_actor_sub(&headers).ok_or(StatusCode::UNAUTHORIZED)?;
    state
        .store
        .rate_work(&work_id, &user_sub, req)
        .map(Json)
        .ok_or(StatusCode::NOT_FOUND)
}

async fn list_comments(
    State(state): State<AppState>,
    Path(work_id): Path<String>,
    Query(query): Query<ListCommentsQuery>,
) -> Result<Json<CommentsResponse>, StatusCode> {
    state
        .store
        .list_comments(&work_id, query.chapter)
        .map(|comments| Json(CommentsResponse { comments }))
        .ok_or(StatusCode::NOT_FOUND)
}

async fn post_comment(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(work_id): Path<String>,
    Json(req): Json<PostCommentRequest>,
) -> Result<(StatusCode, Json<CommentRecord>), StatusCode> {
    let user_sub = extract_actor_sub(&headers).ok_or(StatusCode::UNAUTHORIZED)?;
    let handle = format!("reader_{}", &user_sub[..user_sub.len().min(8)]);
    state
        .store
        .add_comment(&work_id, &handle, req)
        .map(|c| (StatusCode::CREATED, Json(c)))
        .ok_or(StatusCode::BAD_REQUEST)
}

/// Extracts a stable pseudonymous actor key from an Authorization Bearer token.
/// Production deployments verify GLC OIDC JWT signatures against JWKS at the gateway/middleware.
fn extract_actor_sub(headers: &HeaderMap) -> Option<String> {
    let auth = headers.get("authorization")?.to_str().ok()?;
    let token = auth.strip_prefix("Bearer ")?.trim();
    if token.len() < 8 {
        return None;
    }
    let mut hash: u64 = 0xcbf29ce484222325;
    for b in token.as_bytes() {
        hash ^= *b as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    Some(format!("{hash:016x}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use axum::http::Request;
    use http_body_util::BodyExt;
    use tower::ServiceExt;

    #[tokio::test]
    async fn deduplicates_works_and_handles_ratings_and_chapter_comments() {
        let app = build_router(AppState {
            store: Arc::new(CatalogStore::new()),
        });

        let resolve_1 = Request::builder()
            .method("POST")
            .uri("/v1/works/resolve")
            .header("content-type", "application/json")
            .body(Body::from(
                serde_json::json!({
                    "title": "Solo Leveling",
                    "author": "Chugong",
                    "fingerprint": {
                        "normalizedTitle": "solo leveling",
                        "normalizedAuthor": "chugong",
                        "externalIds": { "anilist": 105398 }
                    }
                })
                .to_string(),
            ))
            .unwrap();
        let resp1 = app.clone().oneshot(resolve_1).await.unwrap();
        assert_eq!(resp1.status(), StatusCode::OK);
        let bytes1 = resp1.into_body().collect().await.unwrap().to_bytes();
        let work1: WorkSummary = serde_json::from_slice(&bytes1).unwrap();

        // Second source with alternate title formatting & same AniList ID resolves to same canonical work
        let resolve_2 = Request::builder()
            .method("POST")
            .uri("/v1/works/resolve")
            .header("content-type", "application/json")
            .body(Body::from(
                serde_json::json!({
                    "title": "Only I Level Up (Solo Leveling)",
                    "author": "Chugong",
                    "fingerprint": {
                        "normalizedTitle": "only i level up solo leveling",
                        "normalizedAuthor": "chugong",
                        "externalIds": { "anilist": 105398 }
                    }
                })
                .to_string(),
            ))
            .unwrap();
        let resp2 = app.clone().oneshot(resolve_2).await.unwrap();
        let bytes2 = resp2.into_body().collect().await.unwrap().to_bytes();
        let work2: WorkSummary = serde_json::from_slice(&bytes2).unwrap();
        assert_eq!(work1.work_id, work2.work_id);

        // Unauthenticated rating is rejected
        let unauth = Request::builder()
            .method("PUT")
            .uri(format!("/v1/works/{}/rating", work1.work_id))
            .header("content-type", "application/json")
            .body(Body::from(r#"{"stars":5}"#))
            .unwrap();
        assert_eq!(
            app.clone().oneshot(unauth).await.unwrap().status(),
            StatusCode::UNAUTHORIZED
        );

        // Authenticated rating + spoiler-tagged chapter comment succeed
        let rate_req = Request::builder()
            .method("PUT")
            .uri(format!("/v1/works/{}/rating", work1.work_id))
            .header("content-type", "application/json")
            .header("authorization", "Bearer glc_demo_token_123456")
            .body(Body::from(r#"{"stars":5,"review":"Incredible art"}"#))
            .unwrap();
        let rate_resp = app.clone().oneshot(rate_req).await.unwrap();
        assert_eq!(rate_resp.status(), StatusCode::OK);
        let rated: WorkSummary =
            serde_json::from_slice(&rate_resp.into_body().collect().await.unwrap().to_bytes())
                .unwrap();
        assert_eq!(rated.average_rating, 5.0);
        assert_eq!(rated.rating_count, 1);

        let comment_req = Request::builder()
            .method("POST")
            .uri(format!("/v1/works/{}/comments", work1.work_id))
            .header("content-type", "application/json")
            .header("authorization", "Bearer glc_demo_token_123456")
            .body(Body::from(
                r#"{"body":"Arise scene gave chills","chapterNumber":45.0,"isSpoiler":true}"#,
            ))
            .unwrap();
        let comment_resp = app.clone().oneshot(comment_req).await.unwrap();
        assert_eq!(comment_resp.status(), StatusCode::CREATED);

        let fetch_ch = Request::builder()
            .method("GET")
            .uri(format!("/v1/works/{}/comments?chapter=45", work1.work_id))
            .body(Body::empty())
            .unwrap();
        let comments_resp = app.clone().oneshot(fetch_ch).await.unwrap();
        let fetched: CommentsResponse = serde_json::from_slice(
            &comments_resp
                .into_body()
                .collect()
                .await
                .unwrap()
                .to_bytes(),
        )
        .unwrap();
        assert_eq!(fetched.comments.len(), 1);
        assert!(fetched.comments[0].is_spoiler);
    }
}
