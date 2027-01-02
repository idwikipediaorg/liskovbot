use chrono::{DateTime, Utc};
use reqwest::blocking::Client;
use serde::Deserialize;
use serde_json::Value;
use std::error::Error;
use std::fs;

pub type BotResult<T> = Result<T, Box<dyn Error>>;

#[derive(Debug, Deserialize)]
pub struct Config {
    pub wiki: WikiConfig,
    #[serde(rename = "summary-start")]
    pub summary_start: String,
    #[serde(rename = "summary-end")]
    pub summary_end: String,
    pub bots: BotsConfig,
}

#[derive(Debug, Deserialize)]
pub struct WikiConfig {
    pub url: String,
    pub username: String,
    pub password: String,
}

#[derive(Debug, Deserialize)]
pub struct BotsConfig {
    pub clerk: ClerkConfig,
    pub archive: ArchiveConfig,
    pub defcon: DefconConfig,
    #[serde(default = "default_sandbox_config")]
    pub sandbox: SandboxConfig,
}

#[derive(Debug, Deserialize)]
pub struct ClerkConfig {
    pub pages: Vec<String>,
    pub max_age_hours: i64,
    #[serde(default = "default_clerk_interval_seconds")]
    pub interval_seconds: u64,
    pub finish_keywords: Vec<String>,
}

fn default_clerk_interval_seconds() -> u64 {
    300
}

#[derive(Debug, Deserialize)]
pub struct ArchiveConfig {
    pub ppp: PppArchiveConfig,
    pub pph: PphArchiveConfig,
}

#[derive(Debug, Deserialize)]
pub struct PppArchiveConfig {
    pub base_page: String,
    pub archive_subpath: String,
    pub interval_minutes: u64,
    pub minimum_age_hours: i64,
    pub section_whitelist: String,
}

#[derive(Debug, Deserialize)]
pub struct PphArchiveConfig {
    pub base_page: String,
    pub subpages: Vec<String>,
    pub archive_subpath: String,
    pub interval_minutes: Option<u64>,
    pub interval_seconds: Option<u64>,
    pub minimum_age_hours: i64,
    pub status_whitelist: Vec<String>,
    pub status_blacklist: Vec<String>,
}

impl PphArchiveConfig {
    pub fn poll_interval_seconds(&self) -> Option<u64> {
        self.interval_minutes
            .map(|minutes| minutes.saturating_mul(60))
            .or(self.interval_seconds)
    }
}

#[derive(Debug, Deserialize)]
pub struct DefconConfig {
    pub target_page: String,
    pub interval_minutes: i64,
    pub vandalism_keywords: Vec<String>,
    pub not_vandalism_keywords: Vec<String>,
    pub template: String,
}

#[derive(Debug, Deserialize)]
pub struct SandboxConfig {
    pub page: String,
    pub interval_minutes: Option<u64>,
    pub interval_seconds: Option<u64>,
    pub minimum_age_minutes: i64,
}

impl SandboxConfig {
    pub fn poll_interval_seconds(&self) -> Option<u64> {
        self.interval_minutes
            .map(|minutes| minutes.saturating_mul(60))
            .or(self.interval_seconds)
    }
}

fn default_sandbox_config() -> SandboxConfig {
    SandboxConfig {
        page: "Wikipedia:Bak pasir".to_owned(),
        interval_minutes: Some(5),
        interval_seconds: None,
        minimum_age_minutes: 15,
    }
}

impl Config {
    pub fn load() -> BotResult<Self> {
        let contents = fs::read_to_string("config.json")?;
        let config: Self = serde_json::from_str(&contents)?;
        if config.wiki.url.is_empty()
            || config.wiki.username.is_empty()
            || config.wiki.password.is_empty()
        {
            return Err("wiki.url, wiki.username, and wiki.password must be set".into());
        }
        match (
            config.bots.archive.pph.interval_minutes,
            config.bots.archive.pph.interval_seconds,
        ) {
            (Some(_), Some(_)) => {
                return Err(
                    "configure only one of bots.archive.pph.interval_minutes or interval_seconds"
                        .into(),
                );
            }
            (None, None) => {
                return Err(
                    "bots.archive.pph.interval_minutes or interval_seconds must be set".into(),
                );
            }
            _ => {}
        }
        match (
            config.bots.sandbox.interval_minutes,
            config.bots.sandbox.interval_seconds,
        ) {
            (Some(_), Some(_)) => {
                return Err(
                    "configure only one of bots.sandbox.interval_minutes or interval_seconds"
                        .into(),
                );
            }
            (None, None) => {
                return Err("bots.sandbox.interval_minutes or interval_seconds must be set".into());
            }
            _ => {}
        }
        Ok(config)
    }
    pub fn summary(&self, detail: &str) -> String {
        format!("{}{}{}", self.summary_start, detail, self.summary_end)
    }
}

#[derive(Debug, Clone)]
pub struct WikiPage {
    pub title: String,
    pub text: String,
    pub revision_id: Option<u64>,
}

#[derive(Debug, Clone)]
pub struct WikiRevision {
    pub revision_id: u64,
    pub timestamp: DateTime<Utc>,
    pub text: String,
}

#[derive(Debug, Clone)]
pub struct ProtectionLogEntry {
    pub action: String,
    pub user: String,
    pub level: Option<String>,
    pub expiry: Option<String>,
    pub timestamp: DateTime<Utc>,
}

pub struct WikiClient {
    client: Client,
    api_url: String,
    csrf_token: String,
}

impl WikiClient {
    pub fn login(config: &WikiConfig) -> BotResult<Self> {
        let client = Client::builder()
            .user_agent("LiskovBot/0.1 (https://id.wikipedia.org/wiki/Pengguna:Li%C5%A1kovBot)")
            .cookie_store(true)
            .build()?;
        let api_url = config.url.clone();
        let login_token = request(
            &client,
            &api_url,
            &[
                ("action", "query"),
                ("meta", "tokens"),
                ("type", "login"),
                ("format", "json"),
                ("formatversion", "2"),
            ],
        )?["query"]["tokens"]["logintoken"]
            .as_str()
            .ok_or("MediaWiki did not return a login token")?
            .to_owned();
        let login = request(
            &client,
            &api_url,
            &[
                ("action", "login"),
                ("lgname", &config.username),
                ("lgpassword", &config.password),
                ("lgtoken", &login_token),
                ("format", "json"),
                ("formatversion", "2"),
            ],
        )?;
        if login["login"]["result"].as_str() != Some("Success") {
            return Err(format!("MediaWiki login failed: {}", login["login"]).into());
        }
        let csrf_token = request(
            &client,
            &api_url,
            &[
                ("action", "query"),
                ("meta", "tokens"),
                ("format", "json"),
                ("formatversion", "2"),
            ],
        )?["query"]["tokens"]["csrftoken"]
            .as_str()
            .ok_or("MediaWiki did not return a CSRF token")?
            .to_owned();

        Ok(Self {
            client,
            api_url,
            csrf_token,
        })
    }
    pub fn get_page(&self, title: &str) -> BotResult<Option<WikiPage>> {
        let response = request(
            &self.client,
            &self.api_url,
            &[
                ("action", "query"),
                ("prop", "revisions"),
                ("rvprop", "ids|content"),
                ("rvslots", "main"),
                ("titles", title),
                ("format", "json"),
                ("formatversion", "2"),
            ],
        )?;
        let page = response["query"]["pages"]
            .as_array()
            .and_then(|pages| pages.first())
            .ok_or("MediaWiki response did not contain a page")?;
        if page.get("missing").is_some() {
            return Ok(None);
        }
        let revision = page["revisions"]
            .as_array()
            .and_then(|revisions| revisions.first())
            .ok_or_else(|| format!("No revision data returned for page {title}"))?;
        let text = revision["slots"]["main"]["content"]
            .as_str()
            .or_else(|| revision["slots"]["main"]["*"].as_str())
            .ok_or_else(|| format!("No page content returned for page {title}"))?;
        Ok(Some(WikiPage {
            title: page["title"].as_str().unwrap_or(title).to_owned(),
            text: text.to_owned(),
            revision_id: revision["revid"].as_u64(),
        }))
    }
    pub fn edit_page(
        &mut self,
        title: &str,
        text: &str,
        summary: &str,
        minor: bool,
        revision_id: Option<u64>,
    ) -> BotResult<()> {
        let mut params = vec![
            ("action".to_owned(), "edit".to_owned()),
            ("title".to_owned(), title.to_owned()),
            ("text".to_owned(), text.to_owned()),
            ("summary".to_owned(), summary.to_owned()),
            ("token".to_owned(), self.csrf_token.clone()),
            ("bot".to_owned(), "1".to_owned()),
            ("minor".to_owned(), if minor { "1" } else { "0" }.to_owned()),
            ("format".to_owned(), "json".to_owned()),
            ("formatversion".to_owned(), "2".to_owned()),
        ];
        if let Some(revision_id) = revision_id {
            params.push(("baserevid".to_owned(), revision_id.to_string()));
        } else {
            params.push(("createonly".to_owned(), "1".to_owned()));
        }
        let response = self.post(&params)?;
        if response["edit"]["result"].as_str() != Some("Success") {
            return Err(format!("MediaWiki edit failed for {title}: {}", response["edit"]).into());
        }
        Ok(())
    }
    pub fn is_protected(&self, title: &str) -> BotResult<bool> {
        let response = request(
            &self.client,
            &self.api_url,
            &[
                ("action", "query"),
                ("prop", "info"),
                ("inprop", "protection"),
                ("titles", title),
                ("format", "json"),
                ("formatversion", "2"),
            ],
        )?;
        let protections = response["query"]["pages"][0]["protection"]
            .as_array()
            .ok_or("MediaWiki response did not contain protection data")?;
        let now = Utc::now();
        Ok(protections.iter().any(|protection| {
            protection["expiry"].as_str().is_some_and(|expiry| {
                expiry == "infinity"
                    || DateTime::parse_from_rfc3339(expiry)
                        .map(|expiry| expiry.with_timezone(&Utc) > now)
                        .unwrap_or(false)
            })
        }))
    }
    pub fn active_blocker(&self, username: &str) -> BotResult<Option<String>> {
        let response = request(
            &self.client,
            &self.api_url,
            &[
                ("action", "query"),
                ("list", "users"),
                ("ususers", username),
                ("usprop", "blockinfo"),
                ("format", "json"),
                ("formatversion", "2"),
            ],
        )?;
        let user = response["query"]["users"]
            .as_array()
            .and_then(|users| users.first())
            .ok_or("MediaWiki response did not contain user information")?;
        Ok(user["blockedby"].as_str().map(str::to_owned))
    }
    pub fn recent_protection_logs(&self, title: &str) -> BotResult<Vec<ProtectionLogEntry>> {
        let response = request(
            &self.client,
            &self.api_url,
            &[
                ("action", "query"),
                ("list", "logevents"),
                ("letype", "protect"),
                ("letitle", title),
                ("leprop", "user|timestamp|details|type"),
                ("lelimit", "2"),
                ("format", "json"),
                ("formatversion", "2"),
            ],
        )?;
        let events = response["query"]["logevents"]
            .as_array()
            .ok_or("MediaWiki response did not contain protection logs")?;
        events
            .iter()
            .map(|event| {
                let timestamp = event["timestamp"]
                    .as_str()
                    .ok_or("Protection log did not contain a timestamp")?;
                let timestamp = DateTime::parse_from_rfc3339(timestamp)?.with_timezone(&Utc);
                let action = event["action"]
                    .as_str()
                    .ok_or("Protection log did not contain an action")?
                    .to_owned();
                let user = event["user"]
                    .as_str()
                    .ok_or("Protection log did not contain a user")?
                    .to_owned();
                let detail = event["params"]["details"]
                    .as_array()
                    .and_then(|details| details.first())
                    .or_else(|| {
                        event["details"]
                            .as_array()
                            .and_then(|details| details.first())
                    });
                Ok(ProtectionLogEntry {
                    action,
                    user,
                    level: detail
                        .and_then(|item| item["level"].as_str())
                        .map(str::to_owned),
                    expiry: detail
                        .and_then(|item| item["expiry"].as_str())
                        .map(str::to_owned),
                    timestamp,
                })
            })
            .collect()
    }
    pub fn last_protector(&self, title: &str) -> BotResult<Option<String>> {
        let response = request(
            &self.client,
            &self.api_url,
            &[
                ("action", "query"),
                ("list", "logevents"),
                ("letype", "protect"),
                ("letitle", title),
                ("leprop", "user"),
                ("lelimit", "5"),
                ("format", "json"),
                ("formatversion", "2"),
            ],
        )?;
        Ok(response["query"]["logevents"]
            .as_array()
            .and_then(|events| events.first())
            .and_then(|event| event["user"].as_str())
            .map(str::to_owned))
    }
    pub fn recent_edit_comments(&self, start: &str, end: &str) -> BotResult<Vec<String>> {
        let mut comments = Vec::new();
        let mut continuation: Option<(String, String)> = None;
        loop {
            let mut params = vec![
                ("action".to_owned(), "query".to_owned()),
                ("list".to_owned(), "recentchanges".to_owned()),
                ("rcstart".to_owned(), start.to_owned()),
                ("rcend".to_owned(), end.to_owned()),
                ("rcdir".to_owned(), "older".to_owned()),
                ("rctype".to_owned(), "edit".to_owned()),
                ("rcprop".to_owned(), "comment".to_owned()),
                ("rclimit".to_owned(), "max".to_owned()),
                ("format".to_owned(), "json".to_owned()),
                ("formatversion".to_owned(), "2".to_owned()),
            ];
            if let Some((continue_value, rccontinue)) = continuation.take() {
                params.push(("continue".to_owned(), continue_value));
                params.push(("rccontinue".to_owned(), rccontinue));
            }
            let response = request_owned(&self.client, &self.api_url, &params)?;
            if let Some(changes) = response["query"]["recentchanges"].as_array() {
                comments.extend(
                    changes
                        .iter()
                        .filter_map(|change| change["comment"].as_str().map(str::to_owned)),
                );
            }
            continuation = response["continue"].as_object().map(|values| {
                (
                    values["continue"].as_str().unwrap_or_default().to_owned(),
                    values["rccontinue"].as_str().unwrap_or_default().to_owned(),
                )
            });
            if continuation.is_none() {
                break;
            }
        }
        Ok(comments)
    }
    fn post(&mut self, params: &[(String, String)]) -> BotResult<Value> {
        let response = request_owned(&self.client, &self.api_url, params);
        match response {
            Ok(value) => Ok(value),
            Err(error) if error.to_string().contains("badtoken") => {
                self.csrf_token = request(
                    &self.client,
                    &self.api_url,
                    &[
                        ("action", "query"),
                        ("meta", "tokens"),
                        ("format", "json"),
                        ("formatversion", "2"),
                    ],
                )?["query"]["tokens"]["csrftoken"]
                    .as_str()
                    .ok_or("MediaWiki did not return a refreshed CSRF token")?
                    .to_owned();
                let refreshed: Vec<_> = params
                    .iter()
                    .map(|(key, value)| {
                        if key == "token" {
                            (key.clone(), self.csrf_token.clone())
                        } else {
                            (key.clone(), value.clone())
                        }
                    })
                    .collect();
                request_owned(&self.client, &self.api_url, &refreshed)
            }
            Err(error) => Err(error),
        }
    }
    pub fn get_recent_revisions(&self, title: &str, limit: u8) -> BotResult<Vec<WikiRevision>> {
        let response = request(
            &self.client,
            &self.api_url,
            &[
                ("action", "query"),
                ("prop", "revisions"),
                ("rvprop", "ids|timestamp|content"),
                ("rvslots", "main"),
                ("rvlimit", &limit.to_string()),
                ("titles", title),
                ("format", "json"),
                ("formatversion", "2"),
            ],
        )?;
        let page = response["query"]["pages"]
            .as_array()
            .and_then(|pages| pages.first())
            .ok_or("MediaWiki response did not contain a page")?;
        if page.get("missing").is_some() {
            return Ok(Vec::new());
        }
        let revisions = page["revisions"]
            .as_array()
            .ok_or_else(|| format!("No revision history returned for page {title}"))?;
        revisions
            .iter()
            .map(|revision| {
                let revision_id = revision["revid"]
                    .as_u64()
                    .ok_or("Revision did not contain an ID")?;
                let timestamp = revision["timestamp"]
                    .as_str()
                    .ok_or("Revision did not contain a timestamp")?;
                let timestamp = DateTime::parse_from_rfc3339(timestamp)?.with_timezone(&Utc);
                let text = revision["slots"]["main"]["content"]
                    .as_str()
                    .or_else(|| revision["slots"]["main"]["*"].as_str())
                    .ok_or_else(|| {
                        format!("No content available for revision {revision_id} of {title}")
                    })?;
                Ok(WikiRevision {
                    revision_id,
                    timestamp,
                    text: text.to_owned(),
                })
            })
            .collect()
    }
}

fn request(client: &Client, url: &str, params: &[(&str, &str)]) -> BotResult<Value> {
    let owned_params = params
        .iter()
        .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
        .collect::<Vec<_>>();
    request_owned(client, url, &owned_params)
}

fn request_owned(client: &Client, url: &str, params: &[(String, String)]) -> BotResult<Value> {
    let action = params
        .iter()
        .find(|(key, _)| key == "action")
        .map_or("unknown action", |(_, value)| value.as_str());
    let response = client.post(url).form(params).send()?;
    let status = response.status();
    let body = response.text()?;
    if !status.is_success() {
        let preview: String = body.chars().take(800).collect();
        return Err(format!(
            "MediaWiki HTTP {status} during action '{action}'; response: {}",
            preview.trim()
        )
        .into());
    }
    let response: Value = serde_json::from_str(&body)
        .map_err(|error| format!("Invalid MediaWiki JSON during action '{action}': {error}"))?;
    if let Some(error) = response.get("error") {
        return Err(format!("MediaWiki API error during action '{action}': {error}").into());
    }
    Ok(response)
}

pub fn parse_indonesian_timestamp(text: &str) -> Option<DateTime<Utc>> {
    latest_indonesian_timestamp(text)
}

pub fn latest_indonesian_timestamp(text: &str) -> Option<DateTime<Utc>> {
    indonesian_timestamps(text).into_iter().max()
}

pub fn indonesian_timestamps(text: &str) -> Vec<DateTime<Utc>> {
    use std::sync::OnceLock;
    static TIME_FIRST: OnceLock<regex::Regex> = OnceLock::new();
    static DATE_FIRST: OnceLock<regex::Regex> = OnceLock::new();
    static ISO: OnceLock<regex::Regex> = OnceLock::new();
    let time_first = TIME_FIRST.get_or_init(|| {
        regex::Regex::new(
            r"(?i)(\d{1,2})[.:](\d{2})[\s,]+(\d{1,2})[\s\u{00a0}\u{200b}]+(januari|februari|maret|april|mei|juni|juli|agustus|september|oktober|november|desember)[\s\u{00a0}\u{200b}]+(\d{4})",
        )
        .expect("static time-first timestamp pattern is valid")
    });
    let date_first = DATE_FIRST.get_or_init(|| {
        regex::Regex::new(
            r"(?i)(\d{1,2})[\s\u{00a0}\u{200b}]+(januari|februari|maret|april|mei|juni|juli|agustus|september|oktober|november|desember)[\s\u{00a0}\u{200b}]+(\d{4})(?:[\s\u{00a0}\u{200b}]+(?:pukul[\s\u{00a0}\u{200b}]*)?(\d{1,2})[.:](\d{2}))?",
        )
        .expect("static date-first timestamp pattern is valid")
    });
    let iso = ISO.get_or_init(|| {
        regex::Regex::new(r"\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}(?:\.\d+)?Z")
            .expect("static ISO timestamp pattern is valid")
    });
    let normalized = text.replace(['\u{00a0}', '\u{200b}'], " ");
    let mut timestamps = Vec::new();
    for captures in time_first.captures_iter(&normalized) {
        if let Some(timestamp) = timestamp_from_captures(
            captures.get(3).map(|value| value.as_str()),
            captures.get(4).map(|value| value.as_str()),
            captures.get(5).map(|value| value.as_str()),
            captures.get(1).map(|value| value.as_str()),
            captures.get(2).map(|value| value.as_str()),
        ) {
            timestamps.push(timestamp);
        }
    }
    for captures in date_first.captures_iter(&normalized) {
        if let Some(timestamp) = timestamp_from_captures(
            captures.get(1).map(|value| value.as_str()),
            captures.get(2).map(|value| value.as_str()),
            captures.get(3).map(|value| value.as_str()),
            captures.get(4).map(|value| value.as_str()),
            captures.get(5).map(|value| value.as_str()),
        ) {
            timestamps.push(timestamp);
        }
    }
    for found in iso.find_iter(&normalized) {
        if let Ok(timestamp) = DateTime::parse_from_rfc3339(found.as_str()) {
            timestamps.push(timestamp.with_timezone(&Utc));
        }
    }
    timestamps.sort_unstable();
    timestamps.dedup();
    timestamps
}

fn timestamp_from_captures(
    day: Option<&str>,
    month_name: Option<&str>,
    year: Option<&str>,
    hour: Option<&str>,
    minute: Option<&str>,
) -> Option<DateTime<Utc>> {
    let day = day?.parse().ok()?;
    let month = match month_name?.to_lowercase().as_str() {
        "januari" => 1,
        "februari" => 2,
        "maret" => 3,
        "april" => 4,
        "mei" => 5,
        "juni" => 6,
        "juli" => 7,
        "agustus" => 8,
        "september" => 9,
        "oktober" => 10,
        "november" => 11,
        "desember" => 12,
        _ => return None,
    };
    let year = year?.parse().ok()?;
    let hour = hour.map_or(Some(0), |value| value.parse().ok())?;
    let minute = minute.map_or(Some(0), |value| value.parse().ok())?;
    chrono::NaiveDate::from_ymd_opt(year, month, day)?
        .and_hms_opt(hour, minute, 0)
        .map(|value| value.and_utc())
}

pub fn split_sections(
    text: &str,
    header_pattern: &str,
) -> BotResult<Vec<(Option<String>, Vec<String>)>> {
    let header = regex::Regex::new(header_pattern)?;
    let mut sections = Vec::new();
    let mut current_header = None;
    let mut body = Vec::new();
    for line in text.lines() {
        if header.is_match(line) {
            if current_header.is_some() || !body.is_empty() {
                sections.push((current_header.take(), std::mem::take(&mut body)));
            }
            current_header = Some(line.to_owned());
        } else {
            body.push(line.to_owned());
        }
    }
    if current_header.is_some() || !body.is_empty() {
        sections.push((current_header, body));
    }
    Ok(sections)
}

pub fn format_sections(sections: &[(Option<String>, Vec<String>)]) -> String {
    sections
        .iter()
        .flat_map(|(header, body)| header.iter().cloned().chain(body.iter().cloned()))
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    use super::{
        Config, format_sections, latest_indonesian_timestamp, parse_indonesian_timestamp,
        split_sections,
    };
    use chrono::{TimeZone, Utc};

    #[test]
    fn parses_indonesian_timestamp_with_and_without_time() {
        assert_eq!(
            parse_indonesian_timestamp("12 Februari 2025 pukul 09.30"),
            Some(Utc.with_ymd_and_hms(2025, 2, 12, 9, 30, 0).unwrap())
        );
        assert_eq!(
            parse_indonesian_timestamp("12 Februari 2025"),
            Some(Utc.with_ymd_and_hms(2025, 2, 12, 0, 0, 0).unwrap())
        );
        assert_eq!(
            parse_indonesian_timestamp("10.39, 22 Desember 2026 (UTC)"),
            Some(Utc.with_ymd_and_hms(2026, 12, 22, 10, 39, 0).unwrap())
        );
        assert_eq!(
            parse_indonesian_timestamp("*: selesai — 10:39, 22 Desember 2026 (UTC)"),
            Some(Utc.with_ymd_and_hms(2026, 12, 22, 10, 39, 0).unwrap())
        );
        assert_eq!(
            parse_indonesian_timestamp("22\u{00a0}Desember\u{00a0}2026 pukul 10.39 (UTC)"),
            Some(Utc.with_ymd_and_hms(2026, 12, 22, 10, 39, 0).unwrap())
        );
        assert_eq!(
            parse_indonesian_timestamp("2026-12-22T10:39:00Z"),
            Some(Utc.with_ymd_and_hms(2026, 12, 22, 10, 39, 0).unwrap())
        );
        assert_eq!(parse_indonesian_timestamp("32 Februari 2025"), None);
    }

    #[test]
    fn selects_latest_timestamp_in_text() {
        assert_eq!(
            latest_indonesian_timestamp(
                "selesai 10.00, 21 Desember 2026 (UTC); diperbarui 10.39, 22 Desember 2026 (UTC)"
            ),
            Some(Utc.with_ymd_and_hms(2026, 12, 22, 10, 39, 0).unwrap())
        );
    }

    #[test]
    fn splitting_and_formatting_sections_preserves_content() {
        let text = "intro\n=== Request ===\nbody\n=== Next ===\nmore";
        let sections = split_sections(text, r"^=== .+ ===$").unwrap();
        assert_eq!(format_sections(&sections), text);
    }

    #[test]
    fn example_config_matches_the_shared_schema() {
        let config: Config =
            serde_json::from_str(include_str!("../../config.json.example")).unwrap();
        assert_eq!(config.wiki.url, "https://id.wikipedia.org/w/api.php");
        assert_eq!(config.bots.clerk.pages.len(), 4);
        assert_eq!(config.bots.archive.ppp.interval_minutes, 5);
        assert_eq!(config.bots.archive.ppp.minimum_age_hours, 6);
        assert_eq!(config.bots.archive.pph.interval_minutes, Some(5));
        assert_eq!(config.bots.archive.pph.poll_interval_seconds(), Some(300));
        assert_eq!(config.bots.archive.pph.minimum_age_hours, 12);
        assert_eq!(config.bots.clerk.interval_seconds, 300);
        assert_eq!(config.bots.defcon.interval_minutes, 60);
        assert_eq!(config.bots.sandbox.page, "Wikipedia:Bak pasir");
        assert_eq!(config.bots.sandbox.interval_minutes, Some(5));
        assert_eq!(config.bots.sandbox.minimum_age_minutes, 15);
    }

    #[test]
    fn older_config_without_sandbox_uses_default_settings() {
        let mut value: serde_json::Value =
            serde_json::from_str(include_str!("../../config.json.example")).unwrap();
        value["bots"].as_object_mut().unwrap().remove("sandbox");
        let config: Config = serde_json::from_value(value).unwrap();
        assert_eq!(config.bots.sandbox.page, "Wikipedia:Bak pasir");
        assert_eq!(config.bots.sandbox.interval_minutes, Some(5));
        assert_eq!(config.bots.sandbox.minimum_age_minutes, 15);
    }

    #[test]
    fn older_config_without_clerk_interval_seconds_uses_default() {
        let mut value: serde_json::Value =
            serde_json::from_str(include_str!("../../config.json.example")).unwrap();
        let clerk = value["bots"]["clerk"].as_object_mut().unwrap();
        clerk.remove("interval_seconds");
        let config: Config = serde_json::from_value(value).unwrap();
        assert_eq!(config.bots.clerk.interval_seconds, 300);
    }

    #[test]
    fn older_sandbox_interval_seconds_setting_remains_supported() {
        let mut value: serde_json::Value =
            serde_json::from_str(include_str!("../../config.json.example")).unwrap();
        let sandbox = value["bots"]["sandbox"].as_object_mut().unwrap();
        sandbox.remove("interval_minutes");
        sandbox.insert("interval_seconds".to_owned(), serde_json::json!(300));
        let config: Config = serde_json::from_value(value).unwrap();
        assert_eq!(config.bots.sandbox.poll_interval_seconds(), Some(300));
    }

    #[test]
    fn older_pph_interval_seconds_setting_remains_supported() {
        let mut value: serde_json::Value =
            serde_json::from_str(include_str!("../../config.json.example")).unwrap();
        let pph = value["bots"]["archive"]["pph"].as_object_mut().unwrap();
        pph.remove("interval_minutes");
        pph.insert("interval_seconds".to_owned(), serde_json::json!(300));
        let config: Config = serde_json::from_value(value).unwrap();
        assert_eq!(config.bots.archive.pph.poll_interval_seconds(), Some(300));
    }
}
