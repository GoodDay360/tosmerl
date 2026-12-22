use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct TitleCard {
    pub title_ref: String,
    #[serde(rename = "type")]
    pub media_type: String,
    pub simkl_id: String,
    pub title: String,
    pub overview: Option<String>,
    pub poster_url: Option<String>,
    pub fanart_url: Option<String>,
    pub year: Option<i32>,
    #[serde(default)]
    pub genres: Vec<String>,
    pub rating: Option<f64>,
    pub status: Option<String>,
    pub simkl_url: Option<String>,
    #[serde(default)]
    pub stale: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Season {
    pub season: i32,
    pub name: Option<String>,
    pub episode_count: Option<i32>,
}

#[derive(Debug, Clone, Serialize)]
pub struct TitleDetail {
    #[serde(flatten)]
    pub card: TitleCard,
    #[serde(default)]
    pub ids: BTreeMap<String, String>,
    pub runtime: Option<i64>,
    pub release_date: Option<String>,
    #[serde(default)]
    pub seasons: Vec<Season>,
    pub user_state: Option<Value>,
    pub cast: Option<Vec<String>>,
    pub director: Option<String>,
    pub quality: Option<String>,
    pub maturity_rating: Option<String>,
    pub fetched_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Episode {
    pub season: i32,
    pub episode: i32,
    pub title: String,
    pub overview: Option<String>,
    pub air_date: Option<String>,
    pub runtime: Option<i64>,
    pub still_url: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Attribution {
    pub source: String,
    pub label_code: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct TrendingResponse {
    pub items: Vec<TitleCard>,
    pub fetched_at: String,
    pub stale: bool,
    pub attribution: Attribution,
}

#[derive(Debug, Clone, Serialize)]
pub struct BrowseResponse {
    pub items: Vec<TitleCard>,
    pub page: u32,
    pub limit: u32,
    pub has_more: bool,
    pub stale: bool,
    pub fetched_at: String,
    pub source: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct AiringResponse {
    pub items: Vec<TitleCard>,
    pub date: String,
    pub stale: bool,
    pub fetched_at: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct GenreOption {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct GenresResponse {
    pub items: Vec<GenreOption>,
    pub stale: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct SearchResponse {
    pub items: Vec<TitleCard>,
    pub page: u32,
    pub limit: u32,
    pub has_more: bool,
    pub query: String,
    pub stale: bool,
    pub fetched_at: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct EpisodesResponse {
    pub items: Vec<Episode>,
    pub stale: bool,
    pub fetched_at: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct RecommendationsResponse {
    pub items: Vec<TitleCard>,
    pub source: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExternalIdResult {
    #[serde(rename = "type")]
    pub media_type: String,
    pub simkl_id: i64,
    pub simkl_url: String,
}
