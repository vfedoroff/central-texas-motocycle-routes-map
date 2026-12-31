use crate::{conditions::BoxFuture, matcher::CatalogIds};
use axum::body::Bytes;
use chrono::Utc;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, HashMap},
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::sync::RwLock;

pub const MAX_SYNC_ITEMS: usize = 200;
const MAX_DISPLAY_NAME_CHARS: usize = 40;
const MAX_BIKE_CHARS: usize = 60;
const DEFAULT_DISPLAY_NAME: &str = "Rider";
const METADATA_TOKEN_URL: &str =
    "http://metadata.google.internal/computeMetadata/v1/instance/service-accounts/default/token";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum EntityKind {
    Route,
    Place,
    Post,
}

impl EntityKind {
    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "route" => Some(Self::Route),
            "place" => Some(Self::Place),
            "post" => Some(Self::Post),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Route => "route",
            Self::Place => "place",
            Self::Post => "post",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RouteCounts {
    pub likes: u64,
    pub rode: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlaceCounts {
    pub likes: u64,
    pub been_here: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PostCounts {
    pub likes: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EngagementSummaryResponse {
    pub schema_version: u32,
    pub updated_at: String,
    pub routes: BTreeMap<String, RouteCounts>,
    pub places: BTreeMap<String, PlaceCounts>,
    pub posts: BTreeMap<String, PostCounts>,
}

impl EngagementSummaryResponse {
    pub fn empty() -> Self {
        Self {
            schema_version: 1,
            updated_at: Utc::now().to_rfc3339(),
            routes: BTreeMap::new(),
            places: BTreeMap::new(),
            posts: BTreeMap::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UserProfile {
    pub display_name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bike: Option<String>,
}

impl Default for UserProfile {
    fn default() -> Self {
        Self {
            display_name: DEFAULT_DISPLAY_NAME.to_string(),
            bike: None,
        }
    }
}

pub fn sanitize_display_name(raw: Option<&str>) -> String {
    let cleaned = raw
        .unwrap_or("")
        .chars()
        .filter(|c| !c.is_control())
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    if cleaned.is_empty() {
        return DEFAULT_DISPLAY_NAME.to_string();
    }
    cleaned.chars().take(MAX_DISPLAY_NAME_CHARS).collect()
}

pub fn sanitize_bike(raw: Option<&str>) -> Option<String> {
    let cleaned = raw
        .unwrap_or("")
        .chars()
        .filter(|c| !c.is_control())
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    if cleaned.is_empty() {
        None
    } else {
        Some(cleaned.chars().take(MAX_BIKE_CHARS).collect())
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RouteUserState {
    pub liked: bool,
    pub rode: bool,
    #[serde(default)]
    pub bookmarked: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlaceUserState {
    pub liked: bool,
    pub been_here: bool,
    #[serde(default)]
    pub bookmarked: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PostUserState {
    pub liked: bool,
    #[serde(default)]
    pub bookmarked: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MeEngagementResponse {
    pub uid: String,
    pub profile: UserProfile,
    pub routes: BTreeMap<String, RouteUserState>,
    pub places: BTreeMap<String, PlaceUserState>,
    pub posts: BTreeMap<String, PostUserState>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct UpdateEngagementRequest {
    #[serde(default)]
    pub liked: Option<bool>,
    #[serde(default)]
    pub rode: Option<bool>,
    #[serde(default)]
    pub been_here: Option<bool>,
    #[serde(default)]
    pub bookmarked: Option<bool>,
}

impl UpdateEngagementRequest {
    pub fn validate_for(&self, kind: EntityKind) -> Result<(), &'static str> {
        if self.liked.is_none()
            && self.rode.is_none()
            && self.been_here.is_none()
            && self.bookmarked.is_none()
        {
            return Err("at least one of liked, rode, been_here, or bookmarked must be provided");
        }
        match kind {
            EntityKind::Route => {
                if self.been_here.is_some() {
                    return Err("been_here is only valid for places");
                }
            }
            EntityKind::Place => {
                if self.rode.is_some() {
                    return Err("rode is only valid for routes");
                }
            }
            EntityKind::Post => {
                if self.rode.is_some() || self.been_here.is_some() {
                    return Err("only liked or bookmarked is valid for blog posts");
                }
            }
        }
        Ok(())
    }

    pub fn affects_public_counts(&self) -> bool {
        self.liked.is_some() || self.rode.is_some() || self.been_here.is_some()
    }

    pub fn checkin_delta(&self, kind: EntityKind) -> Option<bool> {
        match kind {
            EntityKind::Route => self.rode,
            EntityKind::Place => self.been_here,
            EntityKind::Post => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpdateEngagementResponse {
    pub kind: String,
    pub id: String,
    pub liked: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rode: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub been_here: Option<bool>,
    pub bookmarked: bool,
    pub likes: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rode_count: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub been_here_count: Option<u64>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct SyncLocalRequest {
    #[serde(default)]
    pub rode_routes: Vec<String>,
    #[serde(default)]
    pub been_places: Vec<String>,
    #[serde(default)]
    pub bookmarked_routes: Vec<String>,
    #[serde(default)]
    pub bookmarked_places: Vec<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct UpdateProfileRequest {
    pub display_name: String,
    #[serde(default)]
    pub bike: Option<String>,
}

pub trait EngagementStore: Send + Sync {
    fn fetch_summary(&self) -> BoxFuture<'_, anyhow::Result<EngagementSummaryResponse>>;

    fn get_user_state<'a>(
        &'a self,
        uid: &'a str,
        default_name: Option<&'a str>,
    ) -> BoxFuture<'a, anyhow::Result<MeEngagementResponse>>;

    fn update_vote<'a>(
        &'a self,
        uid: &'a str,
        kind: EntityKind,
        id: &'a str,
        req: UpdateEngagementRequest,
        default_name: Option<&'a str>,
    ) -> BoxFuture<'a, anyhow::Result<(UpdateEngagementResponse, u64)>>;

    fn sync_local<'a>(
        &'a self,
        uid: &'a str,
        rode_routes: Vec<String>,
        been_places: Vec<String>,
        bookmarked_routes: Vec<String>,
        bookmarked_places: Vec<String>,
        default_name: Option<&'a str>,
    ) -> BoxFuture<'a, anyhow::Result<(MeEngagementResponse, u64)>>;

    fn update_profile<'a>(
        &'a self,
        uid: &'a str,
        display_name: String,
        bike: Option<String>,
    ) -> BoxFuture<'a, anyhow::Result<(UserProfile, u64)>>;

    fn delete_user<'a>(&'a self, uid: &'a str) -> BoxFuture<'a, anyhow::Result<u64>>;
}

fn doc_id(kind: EntityKind, id: &str) -> String {
    format!("{}:{id}", kind.as_str())
}

fn parse_doc_id(raw: &str) -> Option<(EntityKind, String)> {
    let (k, id) = raw.split_once(':')?;
    let kind = EntityKind::parse(k)?;
    if id.is_empty() {
        return None;
    }
    Some((kind, id.to_string()))
}

fn build_update_response(
    kind: EntityKind,
    id: &str,
    liked: bool,
    checked_in: bool,
    bookmarked: bool,
    likes: u64,
    checkins: u64,
) -> UpdateEngagementResponse {
    match kind {
        EntityKind::Route => UpdateEngagementResponse {
            kind: kind.as_str().to_string(),
            id: id.to_string(),
            liked,
            rode: Some(checked_in),
            been_here: None,
            bookmarked,
            likes,
            rode_count: Some(checkins),
            been_here_count: None,
        },
        EntityKind::Place => UpdateEngagementResponse {
            kind: kind.as_str().to_string(),
            id: id.to_string(),
            liked,
            rode: None,
            been_here: Some(checked_in),
            bookmarked,
            likes,
            rode_count: None,
            been_here_count: Some(checkins),
        },
        EntityKind::Post => UpdateEngagementResponse {
            kind: kind.as_str().to_string(),
            id: id.to_string(),
            liked,
            rode: None,
            been_here: None,
            bookmarked,
            likes,
            rode_count: None,
            been_here_count: None,
        },
    }
}

#[derive(Clone, Debug, Default)]
struct StoredCounts {
    likes: u64,
    checkins: u64,
}

#[derive(Clone, Debug, Default)]
struct StoredVote {
    liked: bool,
    checked_in: bool,
    bookmarked: bool,
}

#[derive(Default)]
struct InMemoryData {
    counts: HashMap<String, StoredCounts>,
    profiles: HashMap<String, UserProfile>,
    votes: HashMap<String, HashMap<String, StoredVote>>,
}

#[derive(Default)]
pub struct InMemoryEngagementStore {
    data: RwLock<InMemoryData>,
}

impl InMemoryEngagementStore {
    pub fn new() -> Self {
        Self::default()
    }
}

fn apply_vote_delta(
    prev: &StoredVote,
    next_liked: bool,
    next_checked_in: bool,
    counts: &mut StoredCounts,
) {
    if next_liked != prev.liked {
        if next_liked {
            counts.likes = counts.likes.saturating_add(1);
        } else {
            counts.likes = counts.likes.saturating_sub(1);
        }
    }
    if next_checked_in != prev.checked_in {
        if next_checked_in {
            counts.checkins = counts.checkins.saturating_add(1);
        } else {
            counts.checkins = counts.checkins.saturating_sub(1);
        }
    }
}

fn build_user_response(
    uid: &str,
    profile: UserProfile,
    votes: Option<&HashMap<String, StoredVote>>,
) -> MeEngagementResponse {
    let mut routes = BTreeMap::new();
    let mut places = BTreeMap::new();
    let mut posts = BTreeMap::new();

    if let Some(map) = votes {
        for (key, vote) in map {
            if !vote.liked && !vote.checked_in && !vote.bookmarked {
                continue;
            }
            let Some((kind, id)) = parse_doc_id(key) else {
                continue;
            };
            match kind {
                EntityKind::Route => {
                    routes.insert(
                        id,
                        RouteUserState {
                            liked: vote.liked,
                            rode: vote.checked_in,
                            bookmarked: vote.bookmarked,
                        },
                    );
                }
                EntityKind::Place => {
                    places.insert(
                        id,
                        PlaceUserState {
                            liked: vote.liked,
                            been_here: vote.checked_in,
                            bookmarked: vote.bookmarked,
                        },
                    );
                }
                EntityKind::Post => {
                    if vote.liked || vote.bookmarked {
                        posts.insert(
                            id,
                            PostUserState {
                                liked: vote.liked,
                                bookmarked: vote.bookmarked,
                            },
                        );
                    }
                }
            }
        }
    }

    MeEngagementResponse {
        uid: uid.to_string(),
        profile,
        routes,
        places,
        posts,
    }
}

impl EngagementStore for InMemoryEngagementStore {
    fn fetch_summary(&self) -> BoxFuture<'_, anyhow::Result<EngagementSummaryResponse>> {
        Box::pin(async move {
            let guard = self.data.read().await;
            let mut summary = EngagementSummaryResponse::empty();
            for (key, c) in &guard.counts {
                if c.likes == 0 && c.checkins == 0 {
                    continue;
                }
                let Some((kind, id)) = parse_doc_id(key) else {
                    continue;
                };
                match kind {
                    EntityKind::Route => {
                        summary.routes.insert(
                            id,
                            RouteCounts {
                                likes: c.likes,
                                rode: c.checkins,
                            },
                        );
                    }
                    EntityKind::Place => {
                        summary.places.insert(
                            id,
                            PlaceCounts {
                                likes: c.likes,
                                been_here: c.checkins,
                            },
                        );
                    }
                    EntityKind::Post => {
                        if c.likes > 0 {
                            summary.posts.insert(id, PostCounts { likes: c.likes });
                        }
                    }
                }
            }
            Ok(summary)
        })
    }

    fn get_user_state<'a>(
        &'a self,
        uid: &'a str,
        default_name: Option<&'a str>,
    ) -> BoxFuture<'a, anyhow::Result<MeEngagementResponse>> {
        Box::pin(async move {
            let guard = self.data.read().await;
            let profile = guard
                .profiles
                .get(uid)
                .cloned()
                .unwrap_or_else(|| UserProfile {
                    display_name: sanitize_display_name(default_name),
                    bike: None,
                });
            Ok(build_user_response(uid, profile, guard.votes.get(uid)))
        })
    }

    fn update_vote<'a>(
        &'a self,
        uid: &'a str,
        kind: EntityKind,
        id: &'a str,
        req: UpdateEngagementRequest,
        default_name: Option<&'a str>,
    ) -> BoxFuture<'a, anyhow::Result<(UpdateEngagementResponse, u64)>> {
        Box::pin(async move {
            let mut guard = self.data.write().await;
            let mut writes = 0u64;
            if !guard.profiles.contains_key(uid) {
                guard.profiles.insert(
                    uid.to_string(),
                    UserProfile {
                        display_name: sanitize_display_name(default_name),
                        bike: None,
                    },
                );
                writes += 1;
            }

            let key = doc_id(kind, id);
            let prev = guard
                .votes
                .get(uid)
                .and_then(|m| m.get(&key))
                .cloned()
                .unwrap_or_default();

            let next_liked = req.liked.unwrap_or(prev.liked);
            let next_checked_in = req.checkin_delta(kind).unwrap_or(prev.checked_in);
            let next_bookmarked = req.bookmarked.unwrap_or(prev.bookmarked);

            let public_changed = next_liked != prev.liked || next_checked_in != prev.checked_in;
            let private_changed = next_bookmarked != prev.bookmarked;

            let (likes_now, checkins_now) = if public_changed {
                let counts = guard.counts.entry(key.clone()).or_default();
                apply_vote_delta(&prev, next_liked, next_checked_in, counts);
                let l = counts.likes;
                let c = counts.checkins;
                if l == 0 && c == 0 {
                    guard.counts.remove(&key);
                }
                writes += 1;
                (l, c)
            } else {
                let existing = guard.counts.get(&key);
                (
                    existing.map_or(0, |c| c.likes),
                    existing.map_or(0, |c| c.checkins),
                )
            };

            if public_changed || private_changed {
                let user_votes = guard.votes.entry(uid.to_string()).or_default();
                if !next_liked && !next_checked_in && !next_bookmarked {
                    user_votes.remove(&key);
                } else {
                    user_votes.insert(
                        key,
                        StoredVote {
                            liked: next_liked,
                            checked_in: next_checked_in,
                            bookmarked: next_bookmarked,
                        },
                    );
                }
                writes += 1;
            }

            Ok((
                build_update_response(
                    kind,
                    id,
                    next_liked,
                    next_checked_in,
                    next_bookmarked,
                    likes_now,
                    checkins_now,
                ),
                writes,
            ))
        })
    }

    fn sync_local<'a>(
        &'a self,
        uid: &'a str,
        rode_routes: Vec<String>,
        been_places: Vec<String>,
        bookmarked_routes: Vec<String>,
        bookmarked_places: Vec<String>,
        default_name: Option<&'a str>,
    ) -> BoxFuture<'a, anyhow::Result<(MeEngagementResponse, u64)>> {
        Box::pin(async move {
            let mut total_writes = 0u64;
            for id in rode_routes {
                let (_, w) = self
                    .update_vote(
                        uid,
                        EntityKind::Route,
                        &id,
                        UpdateEngagementRequest {
                            liked: None,
                            rode: Some(true),
                            been_here: None,
                            bookmarked: None,
                        },
                        default_name,
                    )
                    .await?;
                total_writes += w;
            }
            for id in been_places {
                let (_, w) = self
                    .update_vote(
                        uid,
                        EntityKind::Place,
                        &id,
                        UpdateEngagementRequest {
                            liked: None,
                            rode: None,
                            been_here: Some(true),
                            bookmarked: None,
                        },
                        default_name,
                    )
                    .await?;
                total_writes += w;
            }
            for id in bookmarked_routes {
                let (_, w) = self
                    .update_vote(
                        uid,
                        EntityKind::Route,
                        &id,
                        UpdateEngagementRequest {
                            liked: None,
                            rode: None,
                            been_here: None,
                            bookmarked: Some(true),
                        },
                        default_name,
                    )
                    .await?;
                total_writes += w;
            }
            for id in bookmarked_places {
                let (_, w) = self
                    .update_vote(
                        uid,
                        EntityKind::Place,
                        &id,
                        UpdateEngagementRequest {
                            liked: None,
                            rode: None,
                            been_here: None,
                            bookmarked: Some(true),
                        },
                        default_name,
                    )
                    .await?;
                total_writes += w;
            }
            let state = self.get_user_state(uid, default_name).await?;
            Ok((state, total_writes))
        })
    }

    fn update_profile<'a>(
        &'a self,
        uid: &'a str,
        display_name: String,
        bike: Option<String>,
    ) -> BoxFuture<'a, anyhow::Result<(UserProfile, u64)>> {
        Box::pin(async move {
            let profile = UserProfile {
                display_name: sanitize_display_name(Some(&display_name)),
                bike: sanitize_bike(bike.as_deref()),
            };
            self.data
                .write()
                .await
                .profiles
                .insert(uid.to_string(), profile.clone());
            Ok((profile, 1))
        })
    }

    fn delete_user<'a>(&'a self, uid: &'a str) -> BoxFuture<'a, anyhow::Result<u64>> {
        Box::pin(async move {
            let mut guard = self.data.write().await;
            let mut writes = 0u64;
            if let Some(user_votes) = guard.votes.remove(uid) {
                for (key, vote) in user_votes {
                    if let Some(counts) = guard.counts.get_mut(&key) {
                        if vote.liked {
                            counts.likes = counts.likes.saturating_sub(1);
                        }
                        if vote.checked_in {
                            counts.checkins = counts.checkins.saturating_sub(1);
                        }
                        if counts.likes == 0 && counts.checkins == 0 {
                            guard.counts.remove(&key);
                        }
                        writes += 1;
                    }
                    writes += 1;
                }
            }
            if guard.profiles.remove(uid).is_some() {
                writes += 1;
            }
            Ok(writes)
        })
    }
}

struct CachedAccessToken {
    token: String,
    expires_at: Instant,
}

pub struct FirestoreEngagementStore {
    project_id: String,
    docs_base: String,
    db_root: String,
    client: reqwest::Client,
    token_cache: RwLock<Option<CachedAccessToken>>,
}

impl FirestoreEngagementStore {
    pub fn new(project_id: String) -> anyhow::Result<Self> {
        let client = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(5))
            .timeout(Duration::from_secs(10))
            .redirect(reqwest::redirect::Policy::none())
            .build()?;
        let db_root = format!("projects/{project_id}/databases/(default)/documents");
        let docs_base = format!("https://firestore.googleapis.com/v1/{db_root}");
        Ok(Self {
            project_id,
            docs_base,
            db_root,
            client,
            token_cache: RwLock::new(None),
        })
    }

    pub fn project_id(&self) -> &str {
        &self.project_id
    }

    async fn access_token(&self) -> anyhow::Result<String> {
        if let Ok(env_token) = std::env::var("GOOGLE_OAUTH_ACCESS_TOKEN") {
            let trimmed = env_token.trim();
            if !trimmed.is_empty() {
                return Ok(trimmed.to_string());
            }
        }

        {
            let guard = self.token_cache.read().await;
            if let Some(cached) = guard.as_ref()
                && cached.expires_at > Instant::now()
            {
                return Ok(cached.token.clone());
            }
        }

        #[derive(Deserialize)]
        struct MetadataToken {
            access_token: String,
            expires_in: u64,
        }

        let resp = self
            .client
            .get(METADATA_TOKEN_URL)
            .header("Metadata-Flavor", "Google")
            .send()
            .await?;
        if !resp.status().is_success() {
            anyhow::bail!("metadata token request failed with HTTP {}", resp.status());
        }
        let body: MetadataToken = resp.json().await?;
        let ttl = body.expires_in.saturating_sub(60).max(30);
        let token = body.access_token;
        let mut guard = self.token_cache.write().await;
        *guard = Some(CachedAccessToken {
            token: token.clone(),
            expires_at: Instant::now() + Duration::from_secs(ttl),
        });
        Ok(token)
    }

    fn doc_name(&self, relative_path: &str) -> String {
        format!("{}/{relative_path}", self.db_root)
    }

    fn doc_url(&self, relative_path: &str) -> String {
        format!("{}/{relative_path}", self.docs_base)
    }

    async fn begin_transaction(&self, token: &str) -> anyhow::Result<String> {
        #[derive(Deserialize)]
        struct BeginResp {
            transaction: String,
        }
        let resp = self
            .client
            .post(format!("{}:beginTransaction", self.docs_base))
            .bearer_auth(token)
            .json(&json!({ "options": { "readWrite": {} } }))
            .send()
            .await?;
        if !resp.status().is_success() {
            anyhow::bail!("Firestore beginTransaction HTTP {}", resp.status());
        }
        let body: BeginResp = resp.json().await?;
        Ok(body.transaction)
    }

    async fn get_doc(
        &self,
        token: &str,
        relative_path: &str,
        transaction: Option<&str>,
    ) -> anyhow::Result<Option<Value>> {
        let mut req = self
            .client
            .get(self.doc_url(relative_path))
            .bearer_auth(token);
        if let Some(tx) = transaction {
            req = req.query(&[("transaction", tx)]);
        }
        let resp = req.send().await?;
        if resp.status() == reqwest::StatusCode::NOT_FOUND {
            return Ok(None);
        }
        if !resp.status().is_success() {
            anyhow::bail!("Firestore GET {relative_path} HTTP {}", resp.status());
        }
        Ok(Some(resp.json().await?))
    }

    async fn commit_writes(
        &self,
        token: &str,
        transaction: Option<&str>,
        writes: Vec<Value>,
    ) -> anyhow::Result<CommitOutcome> {
        let mut payload = serde_json::Map::new();
        if let Some(tx) = transaction {
            payload.insert("transaction".to_string(), Value::String(tx.to_string()));
        }
        payload.insert("writes".to_string(), Value::Array(writes));

        let resp = self
            .client
            .post(format!("{}:commit", self.docs_base))
            .bearer_auth(token)
            .json(&Value::Object(payload))
            .send()
            .await?;
        if resp.status() == reqwest::StatusCode::CONFLICT
            || resp.status() == reqwest::StatusCode::PRECONDITION_FAILED
        {
            return Ok(CommitOutcome::Aborted);
        }
        if !resp.status().is_success() {
            let status = resp.status();
            let text = resp.text().await.unwrap_or_default();
            if text.contains("ABORTED") {
                return Ok(CommitOutcome::Aborted);
            }
            anyhow::bail!("Firestore commit HTTP {status}");
        }
        Ok(CommitOutcome::Committed)
    }

    async fn list_collection(
        &self,
        token: &str,
        collection_path: &str,
    ) -> anyhow::Result<Vec<Value>> {
        let mut docs = Vec::new();
        let mut page_token: Option<String> = None;

        loop {
            let mut req = self
                .client
                .get(self.doc_url(collection_path))
                .bearer_auth(token)
                .query(&[("pageSize", "300")]);
            if let Some(ref pt) = page_token {
                req = req.query(&[("pageToken", pt.as_str())]);
            }
            let resp = req.send().await?;
            if resp.status() == reqwest::StatusCode::NOT_FOUND {
                break;
            }
            if !resp.status().is_success() {
                anyhow::bail!("Firestore list {collection_path} HTTP {}", resp.status());
            }
            let json: Value = resp.json().await?;
            if let Some(arr) = json.get("documents").and_then(Value::as_array) {
                docs.extend(arr.iter().cloned());
            }
            page_token = json
                .get("nextPageToken")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .map(str::to_string);
            if page_token.is_none() {
                break;
            }
        }

        Ok(docs)
    }

    async fn update_vote_once(
        &self,
        token: &str,
        uid: &str,
        kind: EntityKind,
        id: &str,
        req: &UpdateEngagementRequest,
        default_name: Option<&str>,
    ) -> anyhow::Result<Option<(UpdateEngagementResponse, u64)>> {
        let tx = self.begin_transaction(token).await?;
        let key = doc_id(kind, id);
        let vote_rel = format!("users/{uid}/votes/{key}");
        let count_rel = format!("engagement/{key}");
        let profile_rel = format!("users/{uid}");

        let vote_doc = self.get_doc(token, &vote_rel, Some(&tx)).await?;
        let count_doc = self.get_doc(token, &count_rel, Some(&tx)).await?;
        let profile_doc = self.get_doc(token, &profile_rel, Some(&tx)).await?;

        let prev = StoredVote {
            liked: read_bool(vote_doc.as_ref(), "liked"),
            checked_in: read_bool(vote_doc.as_ref(), "checked_in"),
            bookmarked: read_bool(vote_doc.as_ref(), "bookmarked"),
        };
        let mut counts = StoredCounts {
            likes: read_u64(count_doc.as_ref(), "likes"),
            checkins: read_u64(count_doc.as_ref(), "checkins"),
        };

        let next_liked = req.liked.unwrap_or(prev.liked);
        let next_checked_in = req.checkin_delta(kind).unwrap_or(prev.checked_in);
        let next_bookmarked = req.bookmarked.unwrap_or(prev.bookmarked);

        let now_str = Utc::now().to_rfc3339();
        let mut writes = Vec::new();

        if profile_doc.is_none() {
            writes.push(json!({
                "update": {
                    "name": self.doc_name(&profile_rel),
                    "fields": {
                        "display_name": { "stringValue": sanitize_display_name(default_name) },
                        "updated_at": { "stringValue": now_str },
                    }
                }
            }));
        }

        let public_changed = next_liked != prev.liked || next_checked_in != prev.checked_in;
        let private_changed = next_bookmarked != prev.bookmarked;

        if public_changed || private_changed {
            if !next_liked && !next_checked_in && !next_bookmarked {
                if vote_doc.is_some() {
                    writes.push(json!({ "delete": self.doc_name(&vote_rel) }));
                }
            } else {
                writes.push(json!({
                    "update": {
                        "name": self.doc_name(&vote_rel),
                        "fields": {
                            "liked": { "booleanValue": next_liked },
                            "checked_in": { "booleanValue": next_checked_in },
                            "bookmarked": { "booleanValue": next_bookmarked },
                            "updated_at": { "stringValue": now_str },
                        }
                    }
                }));
            }
        }

        if public_changed {
            apply_vote_delta(&prev, next_liked, next_checked_in, &mut counts);

            if counts.likes == 0 && counts.checkins == 0 {
                if count_doc.is_some() {
                    writes.push(json!({ "delete": self.doc_name(&count_rel) }));
                }
            } else {
                writes.push(json!({
                    "update": {
                        "name": self.doc_name(&count_rel),
                        "fields": {
                            "likes": { "integerValue": counts.likes.to_string() },
                            "checkins": { "integerValue": counts.checkins.to_string() },
                        }
                    }
                }));
            }
        }

        let write_count = writes.len() as u64;
        match self.commit_writes(token, Some(&tx), writes).await? {
            CommitOutcome::Committed => Ok(Some((
                build_update_response(
                    kind,
                    id,
                    next_liked,
                    next_checked_in,
                    next_bookmarked,
                    counts.likes,
                    counts.checkins,
                ),
                write_count,
            ))),
            CommitOutcome::Aborted => Ok(None),
        }
    }
}

enum CommitOutcome {
    Committed,
    Aborted,
}

fn doc_short_id(doc: &Value) -> Option<&str> {
    doc.get("name")?.as_str()?.rsplit('/').next()
}

fn read_u64(doc: Option<&Value>, field: &str) -> u64 {
    let Some(val) = doc
        .and_then(|d| d.get("fields"))
        .and_then(|f| f.get(field))
        .and_then(|v| v.get("integerValue"))
    else {
        return 0;
    };
    val.as_str()
        .and_then(|s| s.parse::<u64>().ok())
        .or_else(|| val.as_u64())
        .unwrap_or(0)
}

fn read_bool(doc: Option<&Value>, field: &str) -> bool {
    doc.and_then(|d| d.get("fields"))
        .and_then(|f| f.get(field))
        .and_then(|v| v.get("booleanValue"))
        .and_then(Value::as_bool)
        .unwrap_or(false)
}

fn read_string(doc: Option<&Value>, field: &str) -> Option<String> {
    doc.and_then(|d| d.get("fields"))
        .and_then(|f| f.get(field))
        .and_then(|v| v.get("stringValue"))
        .and_then(Value::as_str)
        .map(str::to_string)
}

impl EngagementStore for FirestoreEngagementStore {
    fn fetch_summary(&self) -> BoxFuture<'_, anyhow::Result<EngagementSummaryResponse>> {
        Box::pin(async move {
            let token = self.access_token().await?;
            let docs = self.list_collection(&token, "engagement").await?;
            let mut summary = EngagementSummaryResponse::empty();
            for doc in docs {
                let Some(short_id) = doc_short_id(&doc) else {
                    continue;
                };
                let Some((kind, id)) = parse_doc_id(short_id) else {
                    continue;
                };
                let likes = read_u64(Some(&doc), "likes");
                let checkins = read_u64(Some(&doc), "checkins");
                if likes == 0 && checkins == 0 {
                    continue;
                }
                match kind {
                    EntityKind::Route => {
                        summary.routes.insert(
                            id,
                            RouteCounts {
                                likes,
                                rode: checkins,
                            },
                        );
                    }
                    EntityKind::Place => {
                        summary.places.insert(
                            id,
                            PlaceCounts {
                                likes,
                                been_here: checkins,
                            },
                        );
                    }
                    EntityKind::Post => {
                        if likes > 0 {
                            summary.posts.insert(id, PostCounts { likes });
                        }
                    }
                }
            }
            Ok(summary)
        })
    }

    fn get_user_state<'a>(
        &'a self,
        uid: &'a str,
        default_name: Option<&'a str>,
    ) -> BoxFuture<'a, anyhow::Result<MeEngagementResponse>> {
        Box::pin(async move {
            let token = self.access_token().await?;
            let profile_doc = self.get_doc(&token, &format!("users/{uid}"), None).await?;
            let profile = UserProfile {
                display_name: sanitize_display_name(
                    read_string(profile_doc.as_ref(), "display_name")
                        .as_deref()
                        .or(default_name),
                ),
                bike: sanitize_bike(read_string(profile_doc.as_ref(), "bike").as_deref()),
            };
            let vote_docs = self
                .list_collection(&token, &format!("users/{uid}/votes"))
                .await?;
            let mut map = HashMap::new();
            for doc in vote_docs {
                let Some(short_id) = doc_short_id(&doc) else {
                    continue;
                };
                map.insert(
                    short_id.to_string(),
                    StoredVote {
                        liked: read_bool(Some(&doc), "liked"),
                        checked_in: read_bool(Some(&doc), "checked_in"),
                        bookmarked: read_bool(Some(&doc), "bookmarked"),
                    },
                );
            }
            Ok(build_user_response(uid, profile, Some(&map)))
        })
    }

    fn update_vote<'a>(
        &'a self,
        uid: &'a str,
        kind: EntityKind,
        id: &'a str,
        req: UpdateEngagementRequest,
        default_name: Option<&'a str>,
    ) -> BoxFuture<'a, anyhow::Result<(UpdateEngagementResponse, u64)>> {
        Box::pin(async move {
            let token = self.access_token().await?;
            for _ in 0..2 {
                if let Some(res) = self
                    .update_vote_once(&token, uid, kind, id, &req, default_name)
                    .await?
                {
                    return Ok(res);
                }
            }
            anyhow::bail!("Firestore transaction aborted after retry")
        })
    }

    fn sync_local<'a>(
        &'a self,
        uid: &'a str,
        rode_routes: Vec<String>,
        been_places: Vec<String>,
        bookmarked_routes: Vec<String>,
        bookmarked_places: Vec<String>,
        default_name: Option<&'a str>,
    ) -> BoxFuture<'a, anyhow::Result<(MeEngagementResponse, u64)>> {
        Box::pin(async move {
            let mut total_writes = 0u64;
            for id in rode_routes {
                let (_, w) = self
                    .update_vote(
                        uid,
                        EntityKind::Route,
                        &id,
                        UpdateEngagementRequest {
                            liked: None,
                            rode: Some(true),
                            been_here: None,
                            bookmarked: None,
                        },
                        default_name,
                    )
                    .await?;
                total_writes += w;
            }
            for id in been_places {
                let (_, w) = self
                    .update_vote(
                        uid,
                        EntityKind::Place,
                        &id,
                        UpdateEngagementRequest {
                            liked: None,
                            rode: None,
                            been_here: Some(true),
                            bookmarked: None,
                        },
                        default_name,
                    )
                    .await?;
                total_writes += w;
            }
            for id in bookmarked_routes {
                let (_, w) = self
                    .update_vote(
                        uid,
                        EntityKind::Route,
                        &id,
                        UpdateEngagementRequest {
                            liked: None,
                            rode: None,
                            been_here: None,
                            bookmarked: Some(true),
                        },
                        default_name,
                    )
                    .await?;
                total_writes += w;
            }
            for id in bookmarked_places {
                let (_, w) = self
                    .update_vote(
                        uid,
                        EntityKind::Place,
                        &id,
                        UpdateEngagementRequest {
                            liked: None,
                            rode: None,
                            been_here: None,
                            bookmarked: Some(true),
                        },
                        default_name,
                    )
                    .await?;
                total_writes += w;
            }
            let state = self.get_user_state(uid, default_name).await?;
            Ok((state, total_writes))
        })
    }

    fn update_profile<'a>(
        &'a self,
        uid: &'a str,
        display_name: String,
        bike: Option<String>,
    ) -> BoxFuture<'a, anyhow::Result<(UserProfile, u64)>> {
        Box::pin(async move {
            let token = self.access_token().await?;
            let clean_name = sanitize_display_name(Some(&display_name));
            let clean_bike = sanitize_bike(bike.as_deref());
            let mut fields = serde_json::Map::new();
            fields.insert(
                "display_name".to_string(),
                json!({ "stringValue": clean_name }),
            );
            if let Some(ref b) = clean_bike {
                fields.insert("bike".to_string(), json!({ "stringValue": b }));
            } else {
                fields.insert("bike".to_string(), json!({ "nullValue": Value::Null }));
            }
            fields.insert(
                "updated_at".to_string(),
                json!({ "stringValue": Utc::now().to_rfc3339() }),
            );

            let writes = vec![json!({
                "update": {
                    "name": self.doc_name(&format!("users/{uid}")),
                    "fields": Value::Object(fields),
                }
            })];
            match self.commit_writes(&token, None, writes).await? {
                CommitOutcome::Committed => Ok((
                    UserProfile {
                        display_name: clean_name,
                        bike: clean_bike,
                    },
                    1,
                )),
                CommitOutcome::Aborted => anyhow::bail!("Firestore profile commit aborted"),
            }
        })
    }

    fn delete_user<'a>(&'a self, uid: &'a str) -> BoxFuture<'a, anyhow::Result<u64>> {
        Box::pin(async move {
            let token = self.access_token().await?;
            let vote_docs = self
                .list_collection(&token, &format!("users/{uid}/votes"))
                .await?;
            let mut total_writes = 0u64;

            for doc in vote_docs {
                let Some(short_id) = doc_short_id(&doc) else {
                    continue;
                };
                if parse_doc_id(short_id).is_none() {
                    continue;
                }
                // Decrement aggregate counters and remove the vote document atomically.
                for _ in 0..2 {
                    let tx = self.begin_transaction(&token).await?;
                    let vote_rel = format!("users/{uid}/votes/{short_id}");
                    let count_rel = format!("engagement/{short_id}");
                    let vdoc = self.get_doc(&token, &vote_rel, Some(&tx)).await?;
                    let cdoc = self.get_doc(&token, &count_rel, Some(&tx)).await?;
                    let liked = read_bool(vdoc.as_ref(), "liked");
                    let checked_in = read_bool(vdoc.as_ref(), "checked_in");
                    let mut likes = read_u64(cdoc.as_ref(), "likes");
                    let mut checkins = read_u64(cdoc.as_ref(), "checkins");
                    let mut writes = Vec::new();
                    if vdoc.is_some() {
                        writes.push(json!({ "delete": self.doc_name(&vote_rel) }));
                    }
                    if liked {
                        likes = likes.saturating_sub(1);
                    }
                    if checked_in {
                        checkins = checkins.saturating_sub(1);
                    }
                    if cdoc.is_some() && (liked || checked_in) {
                        if likes == 0 && checkins == 0 {
                            writes.push(json!({ "delete": self.doc_name(&count_rel) }));
                        } else {
                            writes.push(json!({
                                "update": {
                                    "name": self.doc_name(&count_rel),
                                    "fields": {
                                        "likes": { "integerValue": likes.to_string() },
                                        "checkins": { "integerValue": checkins.to_string() },
                                    }
                                }
                            }));
                        }
                    }
                    let count = writes.len() as u64;
                    if let CommitOutcome::Committed =
                        self.commit_writes(&token, Some(&tx), writes).await?
                    {
                        total_writes += count;
                        break;
                    }
                }
            }

            let del_profile = vec![json!({
                "delete": self.doc_name(&format!("users/{uid}"))
            })];
            self.commit_writes(&token, None, del_profile).await?;
            total_writes += 1;
            Ok(total_writes)
        })
    }
}

struct CachedSummary {
    bytes: Bytes,
    etag: String,
    fetched_at: Instant,
}

pub struct EngagementService {
    store: Arc<dyn EngagementStore>,
    pub catalog_ids: CatalogIds,
    cache_ttl: Duration,
    cache: RwLock<Option<CachedSummary>>,
}

impl EngagementService {
    pub fn new(
        store: Arc<dyn EngagementStore>,
        catalog_ids: CatalogIds,
        cache_ttl: Duration,
    ) -> Self {
        Self {
            store,
            catalog_ids,
            cache_ttl,
            cache: RwLock::new(None),
        }
    }

    pub async fn get_summary_encoded(&self) -> anyhow::Result<(Bytes, String)> {
        {
            let guard = self.cache.read().await;
            if let Some(cached) = guard.as_ref()
                && cached.fetched_at.elapsed() < self.cache_ttl
            {
                return Ok((cached.bytes.clone(), cached.etag.clone()));
            }
        }

        let summary = self.store.fetch_summary().await?;
        let bytes = Bytes::from(serde_json::to_vec(&summary)?);
        let etag = compute_summary_etag(&bytes);
        let mut guard = self.cache.write().await;
        *guard = Some(CachedSummary {
            bytes: bytes.clone(),
            etag: etag.clone(),
            fetched_at: Instant::now(),
        });
        Ok((bytes, etag))
    }

    pub async fn invalidate_cache(&self) {
        *self.cache.write().await = None;
    }

    pub async fn get_user_state(
        &self,
        uid: &str,
        default_name: Option<&str>,
    ) -> anyhow::Result<MeEngagementResponse> {
        self.store.get_user_state(uid, default_name).await
    }

    pub async fn update_vote(
        &self,
        uid: &str,
        kind: EntityKind,
        id: &str,
        req: UpdateEngagementRequest,
        default_name: Option<&str>,
    ) -> anyhow::Result<(UpdateEngagementResponse, u64)> {
        let affects_public = req.affects_public_counts();
        let res = self
            .store
            .update_vote(uid, kind, id, req, default_name)
            .await?;
        if affects_public {
            self.invalidate_cache().await;
        }
        Ok(res)
    }

    pub async fn sync_local(
        &self,
        uid: &str,
        rode_routes: Vec<String>,
        been_places: Vec<String>,
        bookmarked_routes: Vec<String>,
        bookmarked_places: Vec<String>,
        default_name: Option<&str>,
    ) -> anyhow::Result<(MeEngagementResponse, u64)> {
        let affects_public = !rode_routes.is_empty() || !been_places.is_empty();
        let valid_routes: Vec<String> = rode_routes
            .into_iter()
            .filter(|id| self.catalog_ids.contains("route", id))
            .collect();
        let valid_places: Vec<String> = been_places
            .into_iter()
            .filter(|id| self.catalog_ids.contains("place", id))
            .collect();
        let valid_bookmarked_routes: Vec<String> = bookmarked_routes
            .into_iter()
            .filter(|id| self.catalog_ids.contains("route", id))
            .collect();
        let valid_bookmarked_places: Vec<String> = bookmarked_places
            .into_iter()
            .filter(|id| self.catalog_ids.contains("place", id))
            .collect();
        let res = self
            .store
            .sync_local(
                uid,
                valid_routes,
                valid_places,
                valid_bookmarked_routes,
                valid_bookmarked_places,
                default_name,
            )
            .await?;
        if affects_public {
            self.invalidate_cache().await;
        }
        Ok(res)
    }

    pub async fn update_profile(
        &self,
        uid: &str,
        display_name: String,
        bike: Option<String>,
    ) -> anyhow::Result<(UserProfile, u64)> {
        self.store.update_profile(uid, display_name, bike).await
    }

    pub async fn delete_user(&self, uid: &str) -> anyhow::Result<u64> {
        let writes = self.store.delete_user(uid).await?;
        self.invalidate_cache().await;
        Ok(writes)
    }
}

fn compute_summary_etag(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    let digest = Sha256::digest(bytes);
    format!("\"eng-{}\"", crate::matcher::encode_hex_prefix(&digest, 8))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitizes_profile_fields() {
        assert_eq!(sanitize_display_name(None), "Rider");
        assert_eq!(sanitize_display_name(Some("   \n\t ")), "Rider");
        assert_eq!(
            sanitize_display_name(Some("  Alex \x07 Smith  ")),
            "Alex Smith"
        );
        let long = "a".repeat(80);
        assert_eq!(sanitize_display_name(Some(&long)).chars().count(), 40);

        assert_eq!(sanitize_bike(Some("  ")), None);
        assert_eq!(
            sanitize_bike(Some("Triumph Tiger 900")),
            Some("Triumph Tiger 900".to_string())
        );
    }

    #[tokio::test]
    async fn in_memory_store_handles_toggles_sync_and_delete() {
        let store = Arc::new(InMemoryEngagementStore::new());
        let mut catalog = CatalogIds::default();
        catalog
            .routes
            .insert("r1".to_string(), "Route 1".to_string());
        catalog
            .places
            .insert("p1".to_string(), "Place 1".to_string());
        let svc = EngagementService::new(store, catalog, Duration::from_secs(60));

        // Like and ride twice should be idempotent
        let (res, _) = svc
            .update_vote(
                "u1",
                EntityKind::Route,
                "r1",
                UpdateEngagementRequest {
                    liked: Some(true),
                    rode: Some(true),
                    been_here: None,
                    bookmarked: None,
                },
                Some("Mike"),
            )
            .await
            .unwrap();
        assert_eq!(res.likes, 1);
        assert_eq!(res.rode_count, Some(1));
        assert!(!res.bookmarked);

        let (res2, _) = svc
            .update_vote(
                "u1",
                EntityKind::Route,
                "r1",
                UpdateEngagementRequest {
                    liked: Some(true),
                    rode: Some(true),
                    been_here: None,
                    bookmarked: None,
                },
                Some("Mike"),
            )
            .await
            .unwrap();
        assert_eq!(res2.likes, 1);
        assert_eq!(res2.rode_count, Some(1));

        // Bookmark-only post and place should not affect public counts
        let (post_bm, _) = svc
            .update_vote(
                "u1",
                EntityKind::Post,
                "post-1",
                UpdateEngagementRequest {
                    liked: None,
                    rode: None,
                    been_here: None,
                    bookmarked: Some(true),
                },
                Some("Mike"),
            )
            .await
            .unwrap();
        assert!(post_bm.bookmarked);
        assert!(!post_bm.liked);
        assert_eq!(post_bm.likes, 0);

        let (sum_bytes, _) = svc.get_summary_encoded().await.unwrap();
        let summary_before_sync: EngagementSummaryResponse =
            serde_json::from_slice(&sum_bytes).unwrap();
        assert!(summary_before_sync.posts.is_empty());

        // Sync local merges check-ins and bookmarks without clearing likes and ignores unknown IDs
        let (me, _) = svc
            .sync_local(
                "u1",
                vec!["r1".into(), "missing-route".into()],
                vec!["p1".into()],
                vec!["r1".into(), "missing-route".into()],
                vec!["p1".into()],
                Some("Mike"),
            )
            .await
            .unwrap();
        assert!(me.routes["r1"].liked);
        assert!(me.routes["r1"].rode);
        assert!(me.routes["r1"].bookmarked);
        assert!(me.places["p1"].been_here);
        assert!(me.places["p1"].bookmarked);
        assert!(me.posts["post-1"].bookmarked);

        // Unbookmarking post-1 removes the empty entry cleanly
        let (unbm, _) = svc
            .update_vote(
                "u1",
                EntityKind::Post,
                "post-1",
                UpdateEngagementRequest {
                    liked: None,
                    rode: None,
                    been_here: None,
                    bookmarked: Some(false),
                },
                Some("Mike"),
            )
            .await
            .unwrap();
        assert!(!unbm.bookmarked);
        let me_after = svc.get_user_state("u1", Some("Mike")).await.unwrap();
        assert!(!me_after.posts.contains_key("post-1"));

        // Bookmark-only route is deleted cleanly on delete_user without underflowing counts
        svc.update_vote(
            "u1",
            EntityKind::Route,
            "r1",
            UpdateEngagementRequest {
                liked: Some(false),
                rode: Some(false),
                been_here: None,
                bookmarked: Some(true),
            },
            Some("Mike"),
        )
        .await
        .unwrap();

        // Delete decrements public counters cleanly
        svc.delete_user("u1").await.unwrap();
        let (bytes, _) = svc.get_summary_encoded().await.unwrap();
        let summary: EngagementSummaryResponse = serde_json::from_slice(&bytes).unwrap();
        assert!(summary.routes.is_empty());
        assert!(summary.places.is_empty());
        let me_deleted = svc.get_user_state("u1", Some("Mike")).await.unwrap();
        assert!(me_deleted.routes.is_empty());
        assert!(me_deleted.places.is_empty());
        assert!(me_deleted.posts.is_empty());
    }
}
