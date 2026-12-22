use std::collections::BTreeMap;

use chrono::{DateTime, Datelike, Duration, NaiveDate, NaiveTime, TimeZone, Utc, Weekday};
use chrono_tz::Tz;
use rand::Rng;
use serde_json::{json, Value};

use crate::config::SimklConfig;

use super::types::{Attribution, Episode, GenreOption, Season, TitleCard, TitleDetail};

const POSTER_BASE: &str = "https://simkl.in/posters";
const FANART_BASE: &str = "https://simkl.in/fanart";
const EPISODE_BASE: &str = "https://simkl.in/episodes";
const SIMKL_SITE: &str = "https://simkl.com";

pub fn normalize_media_type(raw: &str) -> Option<&'static str> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "movie" | "movies" | "film" => Some("movie"),
        "tv" | "show" | "shows" | "series" => Some("tv"),
        "anime" => Some("anime"),
        _ => None,
    }
}

pub fn plural_for_type(media_type: &str) -> Option<&'static str> {
    match media_type {
        "movie" => Some("movies"),
        "tv" => Some("tv"),
        "anime" => Some("anime"),
        _ => None,
    }
}

fn scalar_to_string(value: &Value) -> Option<String> {
    match value {
        Value::String(text) if !text.trim().is_empty() => Some(text.trim().to_string()),
        Value::Number(number) => Some(number.to_string()),
        _ => None,
    }
}

fn parse_simkl_id_from_ids(ids: &Value) -> Option<i64> {
    let ids = ids.as_object()?;
    for key in ["simkl_id", "simkl"] {
        if let Some(value) = ids.get(key) {
            if let Some(id) = scalar_to_string(value)
                .and_then(|text| text.parse::<i64>().ok())
                .filter(|id| *id > 0)
            {
                return Some(id);
            }
        }
    }
    None
}

fn image_url(base: &str, raw: Option<&Value>, suffix: &str) -> Option<String> {
    let text = scalar_to_string(raw?)?;
    if text.starts_with("https://") || text.starts_with("http://") {
        return Some(text);
    }
    let cleaned = text.trim_matches('/');
    if cleaned.is_empty() {
        return None;
    }
    Some(format!("{base}/{cleaned}{suffix}.webp"))
}

fn simkl_url_for(value: &Value, media_type: &str, simkl_id: i64) -> String {
    if let Some(raw_url) = value.get("url").and_then(Value::as_str) {
        let trimmed = raw_url.trim();
        if trimmed.starts_with("https://") || trimmed.starts_with("http://") {
            return trimmed.to_string();
        }
        if trimmed.starts_with('/') {
            return format!("{SIMKL_SITE}{trimmed}");
        }
    }
    if let Some(slug) = value
        .get("ids")
        .and_then(|ids| ids.get("slug"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|slug| !slug.is_empty())
    {
        return format!(
            "{SIMKL_SITE}/{}/{}/{slug}",
            plural_for_type(media_type).unwrap_or("movies"),
            simkl_id
        );
    }
    format!(
        "{SIMKL_SITE}/{}/{}",
        plural_for_type(media_type).unwrap_or("movies"),
        simkl_id
    )
}

fn year_from_date(text: &str) -> Option<i32> {
    let trimmed = text.trim();
    let year = if trimmed.len() >= 4 && trimmed.as_bytes()[..4].iter().all(u8::is_ascii_digit) {
        trimmed[..4].parse::<i32>().ok()
    } else {
        trimmed
            .rsplit('/')
            .next()
            .filter(|part| part.len() >= 4 && part.as_bytes()[..4].iter().all(u8::is_ascii_digit))
            .and_then(|part| part[..4].parse::<i32>().ok())
    }?;
    (1800..=2200).contains(&year).then_some(year)
}

fn parse_year(value: &Value) -> Option<i32> {
    if let Some(year) = value.get("year").and_then(Value::as_i64).or_else(|| {
        value
            .get("year")
            .and_then(Value::as_str)
            .and_then(|s| s.parse().ok())
    }) {
        if (1800..=2200).contains(&year) {
            return Some(year as i32);
        }
    }
    for key in ["release_date", "released", "first_aired"] {
        if let Some(text) = value.get(key).and_then(Value::as_str) {
            if let Some(year) = year_from_date(text) {
                return Some(year);
            }
        }
    }
    None
}

fn parse_rating(value: &Value) -> Option<f64> {
    let ratings = value.get("ratings")?.as_object()?;
    for source in ["simkl", "imdb", "mal", "tmdb"] {
        if let Some(rating) = ratings
            .get(source)
            .and_then(|entry| entry.get("rating"))
            .and_then(Value::as_f64)
        {
            if rating.is_finite() && (0.0..=10.0).contains(&rating) {
                return Some(rating);
            }
        }
    }
    None
}

fn parse_genres(value: &Value) -> Vec<String> {
    value
        .get("genres")
        .and_then(Value::as_array)
        .map(|genres| {
            genres
                .iter()
                .filter_map(Value::as_str)
                .map(str::trim)
                .filter(|genre| !genre.is_empty())
                .map(ToString::to_string)
                .collect()
        })
        .unwrap_or_default()
}

pub fn extract_ids(value: &Value) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    if let Some(ids) = value.get("ids").and_then(Value::as_object) {
        for (key, entry) in ids {
            if matches!(
                key.as_str(),
                "simkl"
                    | "simkl_id"
                    | "imdb"
                    | "tmdb"
                    | "tvdb"
                    | "mal"
                    | "anilist"
                    | "anidb"
                    | "kitsu"
            ) {
                if let Some(text) = scalar_to_string(entry) {
                    let canonical = if key == "simkl_id" {
                        "simkl"
                    } else {
                        key.as_str()
                    };
                    out.insert(canonical.to_string(), text);
                }
            }
        }
    }
    out
}

pub fn parse_title_card(value: &Value, expected_type: Option<&str>) -> Option<TitleCard> {
    let simkl_id = parse_simkl_id_from_ids(value.get("ids")?)?;
    let media_type = expected_type
        .and_then(normalize_media_type)
        .or_else(|| {
            value
                .get("endpoint_type")
                .and_then(Value::as_str)
                .and_then(normalize_media_type)
        })
        .or_else(|| {
            value
                .get("type")
                .and_then(Value::as_str)
                .and_then(normalize_media_type)
        })?;

    let title = value
        .get("title")
        .and_then(Value::as_str)
        .or_else(|| value.get("en_title").and_then(Value::as_str))
        .or_else(|| value.get("title_romaji").and_then(Value::as_str))
        .unwrap_or("")
        .trim()
        .to_string();

    Some(TitleCard {
        title_ref: format!("simkl:{simkl_id}"),
        media_type: media_type.to_string(),
        simkl_id: simkl_id.to_string(),
        title,
        overview: value
            .get("overview")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .map(ToString::to_string),
        poster_url: image_url(POSTER_BASE, value.get("poster"), "_m"),
        fanart_url: image_url(FANART_BASE, value.get("fanart"), "_medium"),
        year: parse_year(value),
        genres: parse_genres(value),
        rating: parse_rating(value),
        status: value
            .get("status")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|status| !status.is_empty())
            .map(ToString::to_string),
        simkl_url: Some(simkl_url_for(value, media_type, simkl_id)),
        stale: false,
    })
}

pub fn parse_title_cards(value: &Value, expected_type: Option<&str>) -> Vec<TitleCard> {
    value
        .as_array()
        .map(|items| {
            items
                .iter()
                .filter_map(|item| parse_title_card(item, expected_type))
                .collect()
        })
        .unwrap_or_default()
}

fn parse_seasons(value: &Value) -> Vec<Season> {
    value
        .get("seasons")
        .and_then(Value::as_array)
        .map(|seasons| {
            seasons
                .iter()
                .filter_map(|season| {
                    let number = season
                        .get("season")
                        .or_else(|| season.get("number"))
                        .and_then(Value::as_i64)? as i32;
                    Some(Season {
                        season: number,
                        name: season
                            .get("name")
                            .and_then(Value::as_str)
                            .map(ToString::to_string),
                        episode_count: season
                            .get("episode_count")
                            .or_else(|| season.get("episodes"))
                            .and_then(Value::as_i64)
                            .map(|count| count as i32),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

fn parse_cast(value: &Value) -> Option<Vec<String>> {
    let raw = value.get("cast").or_else(|| value.get("actors"))?;
    let names: Vec<String> = raw
        .as_array()?
        .iter()
        .filter_map(|entry| match entry {
            Value::String(name) => Some(name.trim().to_string()),
            Value::Object(object) => object
                .get("name")
                .and_then(Value::as_str)
                .map(|name| name.trim().to_string()),
            _ => None,
        })
        .filter(|name| !name.is_empty())
        .collect();
    if names.is_empty() {
        None
    } else {
        Some(names)
    }
}

fn parse_director(value: &Value) -> Option<String> {
    let raw = value.get("director")?;
    match raw {
        Value::String(name) if !name.trim().is_empty() => Some(name.trim().to_string()),
        Value::Array(items) => {
            let names: Vec<&str> = items
                .iter()
                .filter_map(Value::as_str)
                .map(str::trim)
                .filter(|name| !name.is_empty())
                .collect();
            if names.is_empty() {
                None
            } else {
                Some(names.join(", "))
            }
        }
        _ => None,
    }
}

fn date_part(raw: Option<&Value>) -> Option<String> {
    let text = raw?.as_str()?.trim();
    if text.is_empty() {
        return None;
    }
    if text.len() >= 10 && text.as_bytes().get(4) == Some(&b'-') {
        Some(text[..10].to_string())
    } else {
        Some(text.to_string())
    }
}

pub fn parse_title_detail(
    value: &Value,
    media_type: &str,
    simkl_id: i64,
    fetched_at: DateTime<Utc>,
) -> TitleDetail {
    let mut card = parse_title_card(value, Some(media_type)).unwrap_or_else(|| TitleCard {
        title_ref: format!("simkl:{simkl_id}"),
        media_type: media_type.to_string(),
        simkl_id: simkl_id.to_string(),
        title: value
            .get("title")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string(),
        overview: None,
        poster_url: None,
        fanart_url: None,
        year: None,
        genres: Vec::new(),
        rating: None,
        status: None,
        simkl_url: Some(simkl_url_for(value, media_type, simkl_id)),
        stale: false,
    });
    card.title_ref = format!("simkl:{simkl_id}");
    card.media_type = media_type.to_string();
    card.simkl_id = simkl_id.to_string();

    let release_date =
        date_part(value.get("released")).or_else(|| date_part(value.get("first_aired")));
    if card.year.is_none() {
        if let Some(date) = &release_date {
            if let Some(year) = year_from_date(date) {
                card.year = Some(year);
            }
        }
    }
    if card.status.is_none() {
        card.status = infer_movie_or_series_status(value, media_type);
    }
    card.simkl_url = Some(simkl_url_for(value, media_type, simkl_id));

    let runtime = value
        .get("runtime")
        .and_then(Value::as_i64)
        .filter(|runtime| *runtime >= 0);

    TitleDetail {
        card,
        ids: extract_ids(value),
        runtime,
        release_date,
        seasons: parse_seasons(value),
        user_state: None,
        cast: parse_cast(value),
        director: parse_director(value),
        quality: value
            .get("quality")
            .and_then(Value::as_str)
            .map(ToString::to_string),
        maturity_rating: value
            .get("certification")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .map(ToString::to_string),
        fetched_at: crate::time::format_timestamp(fetched_at),
    }
}

fn infer_movie_or_series_status(value: &Value, media_type: &str) -> Option<String> {
    if let Some(status) = value
        .get("status")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|status| !status.is_empty())
    {
        return Some(status.to_string());
    }
    let now = Utc::now();
    if media_type == "movie" {
        if let Some(released) = value.get("released").and_then(Value::as_str) {
            if let Ok(date) =
                NaiveDate::parse_from_str(released.get(0..10).unwrap_or(""), "%Y-%m-%d")
            {
                return Some(if date > now.date_naive() {
                    "upcoming".to_string()
                } else {
                    "released".to_string()
                });
            }
        }
    }
    None
}

pub fn parse_episodes(value: &Value) -> Vec<Episode> {
    let Some(items) = value.as_array() else {
        return Vec::new();
    };
    items
        .iter()
        .filter_map(|item| {
            let episode = item.get("episode").and_then(Value::as_i64)?;
            if !(1..=99_999).contains(&episode) {
                return None;
            }
            let season = item
                .get("season")
                .and_then(Value::as_i64)
                .unwrap_or_else(|| {
                    if item.get("type").and_then(Value::as_str) == Some("special") {
                        0
                    } else {
                        1
                    }
                });
            if !(0..=9999).contains(&season) {
                return None;
            }
            let title = item
                .get("title")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|text| !text.is_empty())
                .map(ToString::to_string)
                .unwrap_or_else(|| format!("Episode {episode}"));
            Some(Episode {
                season: season as i32,
                episode: episode as i32,
                title,
                overview: item
                    .get("description")
                    .or_else(|| item.get("overview"))
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|text| !text.is_empty())
                    .map(ToString::to_string),
                air_date: item
                    .get("date")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|text| !text.is_empty())
                    .map(ToString::to_string),
                runtime: item
                    .get("runtime")
                    .and_then(Value::as_i64)
                    .filter(|runtime| *runtime >= 0),
                still_url: image_url(EPISODE_BASE, item.get("img"), "_w"),
            })
        })
        .collect()
}

pub fn attribution() -> Attribution {
    Attribution {
        source: "simkl".to_string(),
        label_code: "attribution.simkl".to_string(),
    }
}

pub fn genres_for_type(media_type: &str) -> Vec<GenreOption> {
    let slugs: &[&str] = match media_type {
        "movie" => &[
            "action",
            "adventure",
            "animation",
            "comedy",
            "crime",
            "documentary",
            "drama",
            "erotica",
            "family",
            "fantasy",
            "history",
            "horror",
            "music",
            "mystery",
            "romance",
            "science-fiction",
            "thriller",
            "tv-movie",
            "war",
            "western",
        ],
        "tv" => &[
            "action",
            "adventure",
            "animation",
            "awards-show",
            "children",
            "comedy",
            "crime",
            "documentary",
            "drama",
            "erotica",
            "family",
            "fantasy",
            "food",
            "game-show",
            "history",
            "home-and-garden",
            "horror",
            "indie",
            "korean-drama",
            "martial-arts",
            "mini-series",
            "musical",
            "mystery",
            "news",
            "podcast",
            "reality",
            "romance",
            "science-fiction",
            "soap",
            "special-interest",
            "sport",
            "suspense",
            "talk-show",
            "thriller",
            "travel",
            "video-game-play",
            "war",
            "western",
        ],
        "anime" => &[
            "action",
            "adventure",
            "comedy",
            "drama",
            "ecchi",
            "educational",
            "fantasy",
            "gag-humor",
            "gore",
            "harem",
            "historical",
            "horror",
            "idol",
            "isekai",
            "josei",
            "kids",
            "magic",
            "martial-arts",
            "mecha",
            "military",
            "music",
            "mystery",
            "mythology",
            "parody",
            "psychological",
            "racing",
            "reincarnation",
            "romance",
            "samurai",
            "school",
            "sci-fi",
            "seinen",
            "shoujo",
            "shoujo-ai",
            "shounen",
            "shounen-ai",
            "slice-of-life",
            "space",
            "sports",
            "strategy-game",
            "super-power",
            "supernatural",
            "thriller",
            "vampire",
            "yaoi",
            "yuri",
        ],
        _ => &[],
    };
    slugs
        .iter()
        .map(|slug| GenreOption {
            id: (*slug).to_string(),
            name: genre_display_name(slug),
        })
        .collect()
}

fn genre_display_name(slug: &str) -> String {
    match slug {
        "science-fiction" => "Science Fiction".to_string(),
        "sci-fi" => "Sci-Fi".to_string(),
        "tv-movie" => "TV Movie".to_string(),
        "game-show" => "Game Show".to_string(),
        "talk-show" => "Talk Show".to_string(),
        "mini-series" => "Mini-Series".to_string(),
        "slice-of-life" => "Slice of Life".to_string(),
        "home-and-garden" => "Home and Garden".to_string(),
        other => other
            .split('-')
            .map(|part| {
                let mut chars = part.chars();
                match chars.next() {
                    Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
                    None => String::new(),
                }
            })
            .collect::<Vec<_>>()
            .join(" "),
    }
}

pub fn ttl_freshness(
    base_ttl_seconds: u64,
    stale_max_seconds: u64,
    now: DateTime<Utc>,
) -> (DateTime<Utc>, DateTime<Utc>) {
    let ttl = jittered_ttl(base_ttl_seconds);
    let fresh_until = now + Duration::seconds(ttl as i64);
    let stale_until = (now + Duration::seconds(stale_max_seconds as i64)).max(fresh_until);
    (fresh_until, stale_until)
}

fn jittered_ttl(base_seconds: u64) -> u64 {
    let max_jitter = (base_seconds / 20).min(300);
    if max_jitter == 0 {
        return base_seconds.max(1);
    }
    let mut rng = rand::thread_rng();
    let jitter = rng.gen_range(0..=max_jitter);
    base_seconds.saturating_sub(jitter).max(1)
}

fn is_active_detail_status(status: Option<&str>) -> bool {
    let Some(status) = status else {
        return false;
    };
    let status = status.to_ascii_lowercase();
    if status.contains("ended") || status.contains("finished") || status.contains("cancel") {
        return false;
    }
    status.contains("airing")
        || status.contains("returning")
        || status.contains("upcoming")
        || status.contains("not_yet")
        || status.contains("planned")
        || status.contains("scheduled")
}

fn release_date_of(value: &Value) -> Option<NaiveDate> {
    for key in ["released", "first_aired", "release_date"] {
        if let Some(text) = value.get(key).and_then(Value::as_str) {
            if let Some(date) = parse_date_prefix(text) {
                return Some(date);
            }
        }
    }
    None
}

fn parse_date_prefix(text: &str) -> Option<NaiveDate> {
    let trimmed = text.trim();
    if trimmed.len() >= 10 {
        if let Ok(date) = NaiveDate::parse_from_str(&trimmed[..10], "%Y-%m-%d") {
            return Some(date);
        }
    }
    None
}

pub fn detail_is_active(value: &Value, now: DateTime<Utc>) -> bool {
    if let Some(status) = value.get("status").and_then(Value::as_str) {
        return is_active_detail_status(Some(status));
    }
    if let Some(date) = release_date_of(value) {
        return date > now.date_naive();
    }
    false
}

pub fn compute_detail_freshness(
    value: &Value,
    config: &SimklConfig,
    now: DateTime<Utc>,
) -> (DateTime<Utc>, DateTime<Utc>) {
    let active = detail_is_active(value, now);
    let base_ttl = if active {
        config.ttl.detail_active_seconds
    } else {
        config.ttl.detail_finished_seconds
    };
    let (mut fresh_until, stale_until) = ttl_freshness(base_ttl, config.ttl.stale_max_seconds, now);
    if active {
        let cap = now + Duration::seconds(config.airing_max_fresh_seconds as i64);
        fresh_until = fresh_until.min(cap);
        if let Some(next_air) = next_airing_from_detail(value, now) {
            let grace = Duration::seconds(config.next_air_grace_seconds as i64);
            fresh_until = fresh_until.min(next_air + grace);
        }
    }
    if fresh_until < now {
        fresh_until = now;
    }
    let stale_until = stale_until.max(fresh_until);
    (fresh_until, stale_until)
}

pub fn compute_episodes_freshness(
    value: &Value,
    config: &SimklConfig,
    now: DateTime<Utc>,
) -> (DateTime<Utc>, DateTime<Utc>) {
    let mut has_unaired = false;
    let mut immediate_expired = false;
    let mut next_air: Option<DateTime<Utc>> = None;

    if let Some(items) = value.as_array() {
        for item in items {
            let aired_flag = item.get("aired").and_then(Value::as_bool);
            let date = item.get("date").and_then(parse_episode_datetime);
            let unaired = aired_flag == Some(false) || date.map(|when| when > now).unwrap_or(false);
            if !unaired {
                continue;
            }
            has_unaired = true;
            match date {
                Some(when) if when <= now => {
                    immediate_expired = true;
                }
                Some(when) => {
                    next_air = Some(match next_air {
                        Some(current) => current.min(when),
                        None => when,
                    });
                }
                None => {}
            }
        }
    }

    let active = has_unaired;
    let base_ttl = if active {
        config.ttl.detail_active_seconds
    } else {
        config.ttl.detail_finished_seconds
    };
    let (mut fresh_until, stale_until) = ttl_freshness(base_ttl, config.ttl.stale_max_seconds, now);
    if immediate_expired {
        fresh_until = now;
    } else if active {
        let cap = now + Duration::seconds(config.airing_max_fresh_seconds as i64);
        fresh_until = fresh_until.min(cap);
        if let Some(next_air) = next_air {
            let grace = Duration::seconds(config.next_air_grace_seconds as i64);
            fresh_until = fresh_until.min(next_air + grace);
        }
    }
    if fresh_until < now {
        fresh_until = now;
    }
    (fresh_until, stale_until.max(fresh_until))
}

fn parse_episode_datetime(value: &Value) -> Option<DateTime<Utc>> {
    let text = value.as_str()?.trim();
    if text.is_empty() {
        return None;
    }
    if let Ok(parsed) = DateTime::parse_from_rfc3339(text) {
        return Some(parsed.with_timezone(&Utc));
    }
    if let Ok(date) = NaiveDate::parse_from_str(text, "%Y-%m-%d") {
        return Some(date.and_hms_opt(0, 0, 0)?.and_utc());
    }
    None
}

pub fn next_airing_from_detail(value: &Value, now: DateTime<Utc>) -> Option<DateTime<Utc>> {
    let airs = value.get("airs")?;
    let day = parse_weekday(airs.get("day")?.as_str()?)?;
    let time = parse_time_of_day(airs.get("time")?.as_str()?)?;
    let tz: Tz = airs
        .get("timezone")
        .and_then(Value::as_str)?
        .trim()
        .parse()
        .ok()?;

    let now_local = now.with_timezone(&tz);
    let today = now_local.date_naive();
    let target_day = day.num_days_from_monday() as i64;
    let current_day = today.weekday().num_days_from_monday() as i64;
    let days_ahead = (target_day - current_day + 7) % 7;

    for extra_week in [0i64, 7i64] {
        let date = today + Duration::days(days_ahead + extra_week);
        let naive = date.and_time(time);
        let Some(local) = tz.from_local_datetime(&naive).earliest() else {
            continue;
        };
        let utc = local.with_timezone(&Utc);
        if utc > now {
            return Some(utc);
        }
    }
    None
}

fn parse_weekday(raw: &str) -> Option<Weekday> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "monday" | "mon" => Some(Weekday::Mon),
        "tuesday" | "tue" | "tues" => Some(Weekday::Tue),
        "wednesday" | "wed" => Some(Weekday::Wed),
        "thursday" | "thu" | "thur" | "thurs" => Some(Weekday::Thu),
        "friday" | "fri" => Some(Weekday::Fri),
        "saturday" | "sat" => Some(Weekday::Sat),
        "sunday" | "sun" => Some(Weekday::Sun),
        _ => None,
    }
}

fn parse_time_of_day(raw: &str) -> Option<NaiveTime> {
    let trimmed = raw.trim();
    let upper = trimmed.to_ascii_uppercase();
    NaiveTime::parse_from_str(&upper, "%I:%M %p")
        .or_else(|_| NaiveTime::parse_from_str(trimmed, "%H:%M"))
        .or_else(|_| NaiveTime::parse_from_str(&upper, "%I:%M%p"))
        .ok()
}

pub fn parse_redirect_location(location: &str) -> Option<super::types::ExternalIdResult> {
    let mut url = url::Url::parse(location.trim()).ok()?;
    let host = url.host_str()?.to_ascii_lowercase();
    if !(host == "simkl.com" || host.ends_with(".simkl.com")) {
        return None;
    }
    let segments: Vec<&str> = url
        .path_segments()?
        .filter(|segment| !segment.is_empty())
        .collect();
    if segments.len() < 2 {
        return None;
    }
    let media_type = match segments[0].to_ascii_lowercase().as_str() {
        "movies" | "movie" => "movie",
        "tv" | "shows" | "show" => "tv",
        "anime" => "anime",
        _ => return None,
    };
    let simkl_id = segments[1].parse::<i64>().ok().filter(|id| *id > 0)?;
    url.set_query(None);
    url.set_fragment(None);
    Some(super::types::ExternalIdResult {
        media_type: media_type.to_string(),
        simkl_id,
        simkl_url: url.to_string(),
    })
}

pub fn title_write_from_card(card: &TitleCard) -> Option<TitleWrite> {
    let simkl_id = card.simkl_id.parse::<i64>().ok()?;
    Some(TitleWrite {
        media_type: card.media_type.clone(),
        simkl_id,
        title: non_empty(&card.title),
        overview: card.overview.clone(),
        poster_url: card.poster_url.clone(),
        fanart_url: card.fanart_url.clone(),
        release_year: card.year.and_then(|year| i16::try_from(year).ok()),
        release_date: None,
        runtime_minutes: None,
        genres: Some(card.genres.clone()),
        rating: card.rating,
        status: card.status.clone(),
        seasons: None,
        watch_links: None,
        ids: Default::default(),
        simkl_url: card.simkl_url.clone(),
        metadata_fetched_at: None,
    })
}

pub fn title_write_from_detail(detail: &TitleDetail) -> Option<TitleWrite> {
    let simkl_id = detail.card.simkl_id.parse::<i64>().ok()?;
    let ids = &detail.ids;
    Some(TitleWrite {
        media_type: detail.card.media_type.clone(),
        simkl_id,
        title: non_empty(&detail.card.title),
        overview: detail.card.overview.clone(),
        poster_url: detail.card.poster_url.clone(),
        fanart_url: detail.card.fanart_url.clone(),
        release_year: detail.card.year.and_then(|year| i16::try_from(year).ok()),
        release_date: detail.release_date.clone(),
        runtime_minutes: detail
            .runtime
            .and_then(|runtime| i32::try_from(runtime).ok()),
        genres: Some(detail.card.genres.clone()),
        rating: detail.card.rating,
        status: detail.card.status.clone(),
        seasons: Some(detail.seasons.clone()),
        watch_links: Some(Vec::new()),
        ids: ids.clone(),
        simkl_url: detail.card.simkl_url.clone(),
        metadata_fetched_at: Some(Utc::now()),
    })
}

fn non_empty(value: &str) -> Option<String> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

#[derive(Debug, Clone)]
pub struct TitleWrite {
    pub media_type: String,
    pub simkl_id: i64,
    pub title: Option<String>,
    pub overview: Option<String>,
    pub poster_url: Option<String>,
    pub fanart_url: Option<String>,
    pub release_year: Option<i16>,
    pub release_date: Option<String>,
    pub runtime_minutes: Option<i32>,
    pub genres: Option<Vec<String>>,
    pub rating: Option<f64>,
    pub status: Option<String>,
    pub seasons: Option<Vec<Season>>,
    pub watch_links: Option<Vec<Value>>,
    pub ids: BTreeMap<String, String>,
    pub simkl_url: Option<String>,
    pub metadata_fetched_at: Option<DateTime<Utc>>,
}

pub fn json_array<T: serde::Serialize>(items: &[T]) -> Value {
    serde_json::to_value(items).unwrap_or_else(|_| json!([]))
}
