use std::sync::Arc;

use axum::{
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode},
    routing::{get, post, put},
    Json, Router,
};
use serde::Deserialize;
use tower_http::cors::{AllowOrigin, Any, CorsLayer};
use tower_http::trace::TraceLayer;

use crate::auth::AuthVerifier;
use crate::models::{
    CatalogStatsResponse, CommentRecord, CommentsResponse, PostCommentRequest, RateRequest,
    ReviewsResponse, WorkListResponse, WorkResolveRequest, WorkSummary,
};
use crate::normalize::normalize_text;
use crate::store::CatalogBackend;

#[derive(Clone)]
pub struct AppState {
    pub store: Arc<CatalogBackend>,
    pub auth: AuthVerifier,
}

#[derive(Debug, Deserialize)]
pub struct ListWorksQuery {
    pub q: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct ListCommentsQuery {
    pub chapter: Option<f64>,
}

// CORS_ALLOWED_ORIGIN unset means any origin (local dev); deploy/compose.yaml sets it.
fn cors_layer(origin: Option<String>) -> CorsLayer {
    let allow = match origin {
        Some(o) => AllowOrigin::exact(
            o.parse()
                .expect("CORS_ALLOWED_ORIGIN is not a valid origin"),
        ),
        None => AllowOrigin::any(),
    };
    CorsLayer::new()
        .allow_origin(allow)
        .allow_methods(Any)
        .allow_headers(Any)
}

pub fn build_router(state: AppState) -> Router {
    let cors = cors_layer(std::env::var("CORS_ALLOWED_ORIGIN").ok());

    Router::new()
        .route("/health", get(health))
        .route("/v1/stats", get(get_stats))
        .route("/v1/works", get(list_works))
        .route("/v1/works/resolve", post(resolve_work))
        .route("/v1/works/{work_id}", get(get_work))
        .route("/v1/works/{work_id}/rating", put(rate_work))
        .route("/v1/works/{work_id}/reviews", get(list_reviews))
        .route(
            "/v1/works/{work_id}/comments",
            get(list_comments).post(post_comment),
        )
        .layer(TraceLayer::new_for_http())
        .layer(cors)
        .with_state(state)
}

async fn health(State(state): State<AppState>) -> Json<serde_json::Value> {
    let backend = match state.store.as_ref() {
        CatalogBackend::Memory(_) => "memory",
        CatalogBackend::Postgres(_) => "postgres",
    };
    Json(serde_json::json!({
        "status": "ok",
        "service": "msync-cloud-api",
        "storage": backend,
        "hostsChapters": false
    }))
}

async fn get_stats(
    State(state): State<AppState>,
) -> Result<Json<CatalogStatsResponse>, StatusCode> {
    state.store.stats().await.map(Json).map_err(|err| {
        tracing::error!(error = %err, "get_stats failed");
        StatusCode::INTERNAL_SERVER_ERROR
    })
}

async fn list_works(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<ListWorksQuery>,
) -> Result<Json<WorkListResponse>, StatusCode> {
    let viewer = state.auth.authenticate(&headers).await;
    let works = state
        .store
        .list_works(query.q.as_deref(), viewer.as_ref().map(|v| v.sub.as_str()))
        .await
        .map_err(|err| {
            tracing::error!(error = %err, "list_works failed");
            StatusCode::INTERNAL_SERVER_ERROR
        })?;
    Ok(Json(WorkListResponse { works }))
}

async fn resolve_work(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<WorkResolveRequest>,
) -> Result<Json<WorkSummary>, StatusCode> {
    if normalize_text(&req.title).is_empty() {
        return Err(StatusCode::BAD_REQUEST);
    }
    let viewer = state.auth.authenticate(&headers).await;
    let summary = state
        .store
        .resolve_or_create(req, viewer.as_ref().map(|v| v.sub.as_str()))
        .await
        .map_err(|err| {
            tracing::error!(error = %err, "resolve_work failed");
            StatusCode::INTERNAL_SERVER_ERROR
        })?;
    Ok(Json(summary))
}

async fn get_work(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(work_id): Path<String>,
) -> Result<Json<WorkSummary>, StatusCode> {
    let viewer = state.auth.authenticate(&headers).await;
    state
        .store
        .get_work(&work_id, viewer.as_ref().map(|v| v.sub.as_str()))
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
        .map(Json)
        .ok_or(StatusCode::NOT_FOUND)
}

async fn rate_work(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(work_id): Path<String>,
    Json(req): Json<RateRequest>,
) -> Result<Json<WorkSummary>, StatusCode> {
    let actor = state
        .auth
        .authenticate(&headers)
        .await
        .ok_or(StatusCode::UNAUTHORIZED)?;
    state
        .store
        .rate_work(&work_id, &actor.sub, &actor.handle, req)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
        .map(Json)
        .ok_or(StatusCode::NOT_FOUND)
}

async fn list_reviews(
    State(state): State<AppState>,
    Path(work_id): Path<String>,
) -> Result<Json<ReviewsResponse>, StatusCode> {
    state
        .store
        .list_reviews(&work_id)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
        .map(|reviews| Json(ReviewsResponse { reviews }))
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
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
        .map(|comments| Json(CommentsResponse { comments }))
        .ok_or(StatusCode::NOT_FOUND)
}

async fn post_comment(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(work_id): Path<String>,
    Json(req): Json<PostCommentRequest>,
) -> Result<(StatusCode, Json<CommentRecord>), StatusCode> {
    let actor = state
        .auth
        .authenticate(&headers)
        .await
        .ok_or(StatusCode::UNAUTHORIZED)?;
    state
        .store
        .add_comment(&work_id, &actor.sub, &actor.handle, req)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
        .map(|c| (StatusCode::CREATED, Json(c)))
        .ok_or(StatusCode::BAD_REQUEST)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::auth::OidcConfig;
    use axum::body::Body;
    use axum::http::Request;
    use http_body_util::BodyExt;
    use tower::ServiceExt;

    #[tokio::test]
    async fn cors_allows_only_the_configured_origin() {
        let app: Router = Router::new()
            .route("/", get(|| async {}))
            .layer(cors_layer(Some("https://msync.glcode.id".into())));
        let req = Request::get("/")
            .header("origin", "https://evil.example")
            .body(Body::empty())
            .unwrap();
        let res = app.oneshot(req).await.unwrap();
        assert_eq!(
            res.headers()["access-control-allow-origin"],
            "https://msync.glcode.id"
        );
    }

    #[tokio::test]
    async fn deduplicates_works_and_handles_ratings_reviews_stats_and_comments() {
        let app = build_router(AppState {
            store: Arc::new(CatalogBackend::memory()),
            auth: AuthVerifier::new(OidcConfig::dev_only()),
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
        let work1: WorkSummary =
            serde_json::from_slice(&resp1.into_body().collect().await.unwrap().to_bytes()).unwrap();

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
        let work2: WorkSummary =
            serde_json::from_slice(&resp2.into_body().collect().await.unwrap().to_bytes()).unwrap();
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

        // Authenticated rating + review + chapter comment succeed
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

        let rev_req = Request::builder()
            .method("GET")
            .uri(format!("/v1/works/{}/reviews", work1.work_id))
            .body(Body::empty())
            .unwrap();
        let rev_resp = app.clone().oneshot(rev_req).await.unwrap();
        let reviews: ReviewsResponse =
            serde_json::from_slice(&rev_resp.into_body().collect().await.unwrap().to_bytes())
                .unwrap();
        assert_eq!(reviews.reviews.len(), 1);
        assert_eq!(reviews.reviews[0].review, "Incredible art");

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

        let stats_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("GET")
                    .uri("/v1/stats")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let stats: CatalogStatsResponse =
            serde_json::from_slice(&stats_resp.into_body().collect().await.unwrap().to_bytes())
                .unwrap();
        assert_eq!(stats.work_count, 1);
        assert_eq!(stats.rating_count, 1);
        assert_eq!(stats.comment_count, 1);
    }

    #[tokio::test]
    async fn strict_oidc_mode_rejects_unsigned_dev_tokens() {
        let strict_cfg = OidcConfig {
            jwks_url: Some("https://accounts.example.invalid/.well-known/jwks.json".into()),
            issuer: Some("https://accounts.example.invalid".into()),
            audience: None,
            allow_dev_bearer: false,
        };
        let app = build_router(AppState {
            store: Arc::new(CatalogBackend::memory()),
            auth: AuthVerifier::new(strict_cfg),
        });
        let req = Request::builder()
            .method("PUT")
            .uri("/v1/works/wrk_missing/rating")
            .header("content-type", "application/json")
            .header("authorization", "Bearer not_a_valid_jwt_token")
            .body(Body::from(r#"{"stars":4}"#))
            .unwrap();
        assert_eq!(
            app.oneshot(req).await.unwrap().status(),
            StatusCode::UNAUTHORIZED
        );
    }
}
