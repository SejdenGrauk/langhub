//! HTTP API for the hub. The browser never talks to SurrealDB.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use axum::extract::{FromRequestParts, Path as AxumPath, Query, State};
use axum::http::{header, request::Parts, HeaderName, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use axum_extra::extract::cookie::{Cookie, CookieJar, SameSite};
use serde::{Deserialize, Serialize};
use tower_http::cors::{AllowOrigin, CorsLayer};
use tower_http::services::{ServeDir, ServeFile};
use tower_http::trace::TraceLayer;

use crate::store::Store;
use crate::user::User;
use crate::{
    comment_threads, ChangeClass, Comment, CommentOpts, Delta, Disposition, Proposal, KINDS,
};

const COOKIE: &str = "langhub_session";

fn session_token(headers: &axum::http::HeaderMap) -> Option<String> {
    let raw = headers.get(header::COOKIE)?.to_str().ok()?;
    for part in raw.split(';') {
        let part = part.trim();
        if let Some(v) = part.strip_prefix("langhub_session=") {
            return Some(v.trim().to_string());
        }
    }
    None
}

#[derive(Clone)]
pub struct AppState {
    pub store: Arc<Store>,
    pub cookie_secure: bool,
}

#[derive(Debug, Serialize)]
struct ErrorBody {
    error: String,
}

enum ApiError {
    Unauthorized,
    Forbidden,
    NotFound,
    BadRequest(String),
    Internal(String),
}

impl From<crate::ProposalError> for ApiError {
    fn from(e: crate::ProposalError) -> Self {
        ApiError::BadRequest(e.to_string())
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let (status, msg) = match self {
            ApiError::Unauthorized => (StatusCode::UNAUTHORIZED, "sign in required".into()),
            ApiError::Forbidden => (StatusCode::FORBIDDEN, "not allowed".into()),
            ApiError::NotFound => (StatusCode::NOT_FOUND, "not found".into()),
            ApiError::BadRequest(m) => (StatusCode::BAD_REQUEST, m),
            ApiError::Internal(m) => (StatusCode::INTERNAL_SERVER_ERROR, m),
        };
        (status, Json(ErrorBody { error: msg })).into_response()
    }
}

struct AuthUser(User);

struct MaybeUser(Option<User>);

impl FromRequestParts<AppState> for AuthUser {
    type Rejection = ApiError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        match MaybeUser::from_request_parts(parts, state).await?.0 {
            Some(u) => Ok(AuthUser(u)),
            None => Err(ApiError::Unauthorized),
        }
    }
}

impl FromRequestParts<AppState> for MaybeUser {
    type Rejection = ApiError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let token = session_token(&parts.headers);
        let Some(token) = token else {
            return Ok(MaybeUser(None));
        };
        let user = state
            .store
            .user_for_session(&token)
            .await
            .map_err(|e| ApiError::Internal(e.to_string()))?;
        Ok(MaybeUser(user))
    }
}

fn session_cookie(token: &str, secure: bool) -> Cookie<'static> {
    let mut c = Cookie::build((COOKIE, token.to_string()))
        .path("/")
        .http_only(true)
        .same_site(SameSite::Lax)
        .max_age(cookie::time::Duration::days(30));
    if secure {
        c = c.secure(true);
    }
    c.build()
}

fn clear_cookie(secure: bool) -> Cookie<'static> {
    let mut c = Cookie::build((COOKIE, ""))
        .path("/")
        .http_only(true)
        .same_site(SameSite::Lax)
        .max_age(cookie::time::Duration::seconds(0));
    if secure {
        c = c.secure(true);
    }
    c.build()
}

#[derive(Deserialize)]
struct AuthBody {
    username: String,
    password: String,
    #[serde(default)]
    display_name: Option<String>,
}

#[derive(Deserialize)]
struct ListProposals {
    #[serde(default)]
    language: Option<String>,
}

#[derive(Serialize)]
struct ProposalView {
    id: String,
    title: String,
    #[serde(rename = "type")]
    kind: String,
    author: String,
    created: String,
    disposition: String,
    language: String,
    change: String,
    requires: Vec<String>,
    supersedes: Vec<String>,
    owns: Vec<String>,
    delta: Delta,
    delta_summary: String,
    notes: String,
}

impl From<Proposal> for ProposalView {
    fn from(p: Proposal) -> Self {
        Self {
            id: p.meta.id,
            title: p.meta.title,
            kind: p.meta.kind,
            author: p.meta.author,
            created: p.meta.created,
            disposition: p.meta.disposition.as_str().to_string(),
            language: p.meta.language,
            change: p.meta.change.as_str().to_string(),
            requires: p.meta.requires,
            supersedes: p.meta.supersedes,
            owns: p.meta.owns,
            delta_summary: p.delta.summary(),
            delta: p.delta,
            notes: p.notes,
        }
    }
}

#[derive(Serialize)]
struct ThreadView {
    root: Comment,
    replies: Vec<Comment>,
}

#[derive(Deserialize)]
struct NewComment {
    body: String,
    #[serde(default)]
    path: Option<String>,
    #[serde(default)]
    parent: Option<String>,
    #[serde(default)]
    rev: Option<i64>,
}

#[derive(Deserialize)]
struct NewProposal {
    title: String,
    #[serde(rename = "type")]
    kind: String,
    language: String,
    #[serde(default)]
    change: ChangeClass,
    #[serde(default)]
    notes: String,
    #[serde(default)]
    requires: Vec<String>,
    #[serde(default)]
    supersedes: Vec<String>,
    #[serde(default)]
    delta: Delta,
}

#[derive(Deserialize)]
struct PatchProposal {
    title: Option<String>,
    notes: Option<String>,
    #[serde(rename = "type")]
    kind: Option<String>,
    change: Option<ChangeClass>,
    delta: Option<Delta>,
    requires: Option<Vec<String>>,
    supersedes: Option<Vec<String>>,
}

#[derive(Deserialize)]
struct DispositionBody {
    #[serde(default)]
    note: String,
}

#[derive(Serialize)]
struct SnapshotView {
    language: String,
    branch: String,
    version: String,
    spec: serde_json::Value,
    gold: Vec<crate::GoldItem>,
    illformed: Vec<crate::IllItem>,
}

#[derive(Serialize)]
struct MetaView {
    kinds: &'static [&'static str],
}

pub fn router(state: AppState, web_dist: Option<PathBuf>) -> Router {
    let api = Router::new()
        .route("/health", get(health))
        .route("/me", get(me))
        .route("/meta", get(meta))
        .route("/auth/register", post(register))
        .route("/auth/login", post(login))
        .route("/auth/logout", post(logout))
        .route("/languages", get(list_languages))
        .route("/languages/{id}", get(get_language))
        .route("/languages/{id}/branches", get(list_branches))
        .route(
            "/languages/{id}/branches/{branch}/snapshot",
            get(get_snapshot),
        )
        .route("/proposals", get(list_proposals).post(create_proposal))
        .route("/proposals/{id}", get(get_proposal).patch(patch_proposal))
        .route(
            "/proposals/{id}/comments",
            get(list_comments).post(add_comment),
        )
        .route("/proposals/{id}/history", get(history))
        .route("/proposals/{id}/accept", post(accept))
        .route("/proposals/{id}/reject", post(reject))
        .route("/proposals/{id}/withdraw", post(withdraw));

    let mut app = Router::new()
        .nest("/api", api)
        .layer(TraceLayer::new_for_http())
        .layer(cors())
        .with_state(state);

    if let Some(dist) = web_dist {
        if dist.is_dir() {
            let index = dist.join("index.html");
            let static_files = ServeDir::new(&dist)
                .append_index_html_on_directories(true)
                .not_found_service(ServeFile::new(index));
            app = app.fallback_service(static_files);
        }
    }
    app
}

fn cors() -> CorsLayer {
    let origins = [
        "http://localhost:5173",
        "http://127.0.0.1:5173",
        "http://localhost:3000",
        "http://127.0.0.1:3000",
    ];
    CorsLayer::new()
        .allow_origin(AllowOrigin::list(
            origins
                .into_iter()
                .filter_map(|s| s.parse::<HeaderValue>().ok()),
        ))
        .allow_methods([
            axum::http::Method::GET,
            axum::http::Method::POST,
            axum::http::Method::PATCH,
            axum::http::Method::DELETE,
            axum::http::Method::OPTIONS,
        ])
        .allow_headers([
            header::CONTENT_TYPE,
            header::ACCEPT,
            HeaderName::from_static("x-requested-with"),
        ])
        .allow_credentials(true)
}

async fn health() -> Json<serde_json::Value> {
    Json(serde_json::json!({ "ok": true }))
}

async fn meta() -> Json<MetaView> {
    Json(MetaView { kinds: KINDS })
}

async fn me(MaybeUser(user): MaybeUser) -> Json<serde_json::Value> {
    Json(serde_json::json!({ "user": user }))
}

async fn register(
    State(st): State<AppState>,
    jar: CookieJar,
    Json(body): Json<AuthBody>,
) -> Result<(CookieJar, Json<User>), ApiError> {
    let user = st
        .store
        .register_user(&body.username, &body.password, body.display_name.as_deref())
        .await?;
    let token = st.store.create_session(&user.username).await?;
    Ok((
        jar.add(session_cookie(&token, st.cookie_secure)),
        Json(user),
    ))
}

async fn login(
    State(st): State<AppState>,
    jar: CookieJar,
    Json(body): Json<AuthBody>,
) -> Result<(CookieJar, Json<User>), ApiError> {
    let user = st
        .store
        .authenticate(&body.username, &body.password)
        .await
        .map_err(|_| ApiError::Unauthorized)?;
    let token = st.store.create_session(&user.username).await?;
    Ok((
        jar.add(session_cookie(&token, st.cookie_secure)),
        Json(user),
    ))
}

async fn logout(
    State(st): State<AppState>,
    jar: CookieJar,
) -> Result<(CookieJar, Json<serde_json::Value>), ApiError> {
    if let Some(c) = jar.get(COOKIE) {
        let _ = st.store.delete_session(c.value()).await;
    }
    Ok((
        jar.add(clear_cookie(st.cookie_secure)),
        Json(serde_json::json!({ "ok": true })),
    ))
}

async fn list_languages(
    State(st): State<AppState>,
) -> Result<Json<Vec<crate::LanguageInfo>>, ApiError> {
    Ok(Json(st.store.list_languages().await?))
}

async fn get_language(
    State(st): State<AppState>,
    AxumPath(id): AxumPath<String>,
) -> Result<Json<crate::LanguageInfo>, ApiError> {
    st.store
        .list_languages()
        .await?
        .into_iter()
        .find(|l| l.id == id)
        .map(Json)
        .ok_or(ApiError::NotFound)
}

async fn list_branches(
    State(st): State<AppState>,
    AxumPath(id): AxumPath<String>,
) -> Result<Json<Vec<crate::BranchInfo>>, ApiError> {
    Ok(Json(st.store.list_branches(Some(&id)).await?))
}

async fn get_snapshot(
    State(st): State<AppState>,
    AxumPath((id, branch)): AxumPath<(String, String)>,
) -> Result<Json<SnapshotView>, ApiError> {
    let snap = st
        .store
        .get_snapshot(&id, &branch, None)
        .await?
        .ok_or(ApiError::NotFound)?;
    Ok(Json(SnapshotView {
        language: snap.language,
        branch: snap.branch,
        version: snap.version.to_string(),
        spec: snap.spec,
        gold: snap.gold,
        illformed: snap.illformed,
    }))
}

async fn list_proposals(
    State(st): State<AppState>,
    Query(q): Query<ListProposals>,
) -> Result<Json<Vec<ProposalView>>, ApiError> {
    let mut list = st.store.list().await?;
    if let Some(lang) = q.language {
        list.retain(|p| p.meta.language == lang);
    }
    Ok(Json(list.into_iter().map(ProposalView::from).collect()))
}

async fn get_proposal(
    State(st): State<AppState>,
    AxumPath(id): AxumPath<String>,
) -> Result<Json<ProposalView>, ApiError> {
    let p = st.store.get(&id).await?.ok_or(ApiError::NotFound)?;
    Ok(Json(ProposalView::from(p)))
}

async fn create_proposal(
    State(st): State<AppState>,
    AuthUser(user): AuthUser,
    Json(body): Json<NewProposal>,
) -> Result<(StatusCode, Json<ProposalView>), ApiError> {
    if body.title.trim().is_empty() {
        return Err(ApiError::BadRequest("title is required".into()));
    }
    if !KINDS.contains(&body.kind.as_str()) {
        return Err(ApiError::BadRequest(format!(
            "unknown type `{}`",
            body.kind
        )));
    }
    let id = st.store.next_slp_id().await?;
    let p = Proposal {
        meta: crate::Meta {
            id: id.clone(),
            title: body.title.trim().to_string(),
            kind: body.kind,
            author: user.username.clone(),
            created: chrono::Utc::now().date_naive().to_string(),
            disposition: Disposition::Draft,
            discussion: None,
            requires: body.requires,
            supersedes: body.supersedes,
            owns: vec![],
            language: body.language,
            change: body.change,
        },
        delta: body.delta,
        notes: body.notes,
    };
    st.store
        .upsert(&p, &user.username, "create", "from web")
        .await?;
    Ok((StatusCode::CREATED, Json(ProposalView::from(p))))
}

async fn patch_proposal(
    State(st): State<AppState>,
    AuthUser(user): AuthUser,
    AxumPath(id): AxumPath<String>,
    Json(body): Json<PatchProposal>,
) -> Result<Json<ProposalView>, ApiError> {
    let mut p = st.store.get(&id).await?.ok_or(ApiError::NotFound)?;
    if !user.can_edit_proposal(&p.meta.author, p.meta.disposition == Disposition::Draft) {
        return Err(ApiError::Forbidden);
    }
    if let Some(t) = body.title {
        p.meta.title = t;
    }
    if let Some(n) = body.notes {
        p.notes = n;
    }
    if let Some(k) = body.kind {
        if !KINDS.contains(&k.as_str()) {
            return Err(ApiError::BadRequest(format!("unknown type `{k}`")));
        }
        p.meta.kind = k;
    }
    if let Some(c) = body.change {
        p.meta.change = c;
    }
    if let Some(d) = body.delta {
        p.delta = d;
    }
    if let Some(r) = body.requires {
        p.meta.requires = r;
    }
    if let Some(s) = body.supersedes {
        p.meta.supersedes = s;
    }
    st.store
        .upsert(&p, &user.username, "edit", "from web")
        .await?;
    Ok(Json(ProposalView::from(p)))
}

async fn list_comments(
    State(st): State<AppState>,
    AxumPath(id): AxumPath<String>,
) -> Result<Json<Vec<ThreadView>>, ApiError> {
    if st.store.get(&id).await?.is_none() {
        return Err(ApiError::NotFound);
    }
    let threads = comment_threads(st.store.comments(&id).await?);
    Ok(Json(
        threads
            .into_iter()
            .map(|(root, replies)| ThreadView { root, replies })
            .collect(),
    ))
}

async fn add_comment(
    State(st): State<AppState>,
    AuthUser(user): AuthUser,
    AxumPath(id): AxumPath<String>,
    Json(body): Json<NewComment>,
) -> Result<(StatusCode, Json<Comment>), ApiError> {
    let c = st
        .store
        .add_comment(
            &id,
            &user.username,
            &body.body,
            CommentOpts {
                parent: body.parent.as_deref(),
                path: body.path.as_deref(),
                rev: body.rev,
            },
        )
        .await?;
    Ok((StatusCode::CREATED, Json(c)))
}

async fn history(
    State(st): State<AppState>,
    AxumPath(id): AxumPath<String>,
) -> Result<Json<Vec<crate::Revision>>, ApiError> {
    if st.store.get(&id).await?.is_none() {
        return Err(ApiError::NotFound);
    }
    Ok(Json(st.store.history(&id).await?))
}

async fn accept(
    State(st): State<AppState>,
    AuthUser(user): AuthUser,
    AxumPath(id): AxumPath<String>,
    Json(body): Json<DispositionBody>,
) -> Result<Json<ProposalView>, ApiError> {
    if !user.role.is_maintainer() {
        return Err(ApiError::Forbidden);
    }
    let p = st
        .store
        .set_disposition(&id, Disposition::Accepted, &user.username, &body.note)
        .await?;
    Ok(Json(ProposalView::from(p)))
}

async fn reject(
    State(st): State<AppState>,
    AuthUser(user): AuthUser,
    AxumPath(id): AxumPath<String>,
    Json(body): Json<DispositionBody>,
) -> Result<Json<ProposalView>, ApiError> {
    if !user.role.is_maintainer() {
        return Err(ApiError::Forbidden);
    }
    let p = st
        .store
        .set_disposition(&id, Disposition::Rejected, &user.username, &body.note)
        .await?;
    Ok(Json(ProposalView::from(p)))
}

async fn withdraw(
    State(st): State<AppState>,
    AuthUser(user): AuthUser,
    AxumPath(id): AxumPath<String>,
    Json(body): Json<DispositionBody>,
) -> Result<Json<ProposalView>, ApiError> {
    let p = st.store.get(&id).await?.ok_or(ApiError::NotFound)?;
    if p.meta.author != user.username && !user.role.is_maintainer() {
        return Err(ApiError::Forbidden);
    }
    let p = st
        .store
        .set_disposition(&id, Disposition::Withdrawn, &user.username, &body.note)
        .await?;
    Ok(Json(ProposalView::from(p)))
}

/// Bind and serve the API (and the SPA if `web_dist` exists).
pub async fn serve(
    store: Store,
    bind: &str,
    web_dist: Option<&Path>,
) -> Result<(), crate::ProposalError> {
    let cookie_secure = std::env::var("LANGHUB_COOKIE_SECURE")
        .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
        .unwrap_or(false);
    let state = AppState {
        store: Arc::new(store),
        cookie_secure,
    };
    let app = router(state, web_dist.map(Path::to_path_buf));
    let listener = tokio::net::TcpListener::bind(bind)
        .await
        .map_err(|e| crate::ProposalError::Message(format!("bind {bind}: {e}")))?;
    axum::serve(listener, app)
        .await
        .map_err(|e| crate::ProposalError::Message(format!("serve: {e}")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::{to_bytes, Body};
    use axum::http::{Request, StatusCode};
    use tower::ServiceExt;

    async fn app() -> Router {
        let store = Store::open_memory().await.unwrap();
        router(
            AppState {
                store: Arc::new(store),
                cookie_secure: false,
            },
            None,
        )
    }

    async fn json_of(res: Response) -> serde_json::Value {
        let bytes = to_bytes(res.into_body(), 1_000_000).await.unwrap();
        serde_json::from_slice(&bytes).unwrap_or(serde_json::Value::Null)
    }

    fn req(method: &str, uri: &str) -> axum::http::request::Builder {
        Request::builder().method(method).uri(uri)
    }

    #[tokio::test]
    async fn public_read_and_auth_write() {
        let app = app().await;
        let res = app
            .clone()
            .oneshot(req("GET", "/api/health").body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK);

        let res = app
            .clone()
            .oneshot(
                req("POST", "/api/proposals")
                    .header("content-type", "application/json")
                    .body(Body::from(
                        r#"{"title":"x","type":"lexicon","language":"demo"}"#,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::UNAUTHORIZED);

        let res = app
            .clone()
            .oneshot(
                req("POST", "/api/auth/register")
                    .header("content-type", "application/json")
                    .body(Body::from(
                        r#"{"username":"alice","password":"correct-horse"}"#,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        if res.status() != StatusCode::OK {
            panic!("register: {} {:?}", res.status(), json_of(res).await);
        }
        let set_cookie = res
            .headers()
            .get("set-cookie")
            .unwrap()
            .to_str()
            .unwrap()
            .to_string();
        let body = json_of(res).await;
        assert_eq!(body["username"], "alice");
        assert_eq!(body["role"], "maintainer");

        let cookie = set_cookie.split(';').next().unwrap();
        let res = app
            .clone()
            .oneshot(
                req("POST", "/api/proposals")
                    .header("content-type", "application/json")
                    .header("cookie", cookie)
                    .body(Body::from(
                        r#"{"title":"Add SAY","type":"lexicon","language":"demo","notes":"n"}"#,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::CREATED);
        let created = json_of(res).await;
        assert_eq!(created["id"], "SLP-0001");
        assert_eq!(created["author"], "alice");

        let res = app
            .clone()
            .oneshot(
                req("POST", "/api/proposals/SLP-0001/comments")
                    .header("content-type", "application/json")
                    .header("cookie", cookie)
                    .body(Body::from(r#"{"body":"looks good","path":"notes"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::CREATED);

        let res = app
            .oneshot(
                req("GET", "/api/proposals/SLP-0001/comments")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK);
        let threads = json_of(res).await;
        assert_eq!(threads[0]["root"]["body"], "looks good");
        assert_eq!(threads[0]["root"]["path"], "/notes");
    }
}
