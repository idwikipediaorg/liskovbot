use bot_common::{
    BotResult, Config, ProtectionLogEntry, WikiClient, latest_indonesian_timestamp, split_sections,
};
use chrono::{DateTime, Duration, Utc};
use regex::Regex;
use std::collections::HashMap;
use std::thread;
use std::time::Duration as SleepDuration;

fn process_reports(client: &mut WikiClient, config: &Config) -> BotResult<()> {
    let settings = &config.bots.clerk;
    let iptv_re = Regex::new(r"(?i)\{\{\s*(?:vandal-m|penggunavandal)\s*\|\s*([^}|]+)")?;
    let uaa_re = Regex::new(r"(?i)\{\{\s*user-uaa\s*\|\s*([^}|]+)")?;
    for title in &settings.pages {
        let Some(page) = client.get_page(title)? else {
            eprintln!("Skipping missing page: {title}");
            continue;
        };
        let lines: Vec<&str> = page.text.lines().collect();
        let mut output = Vec::new();
        let mut changed = false;
        let mut index = 0;
        while index < lines.len() {
            if let Some(user) = iptv_re
                .captures(lines[index])
                .or_else(|| uaa_re.captures(lines[index]))
                .and_then(|capture| capture.get(1))
            {
                let user = user.as_str().trim().to_owned();
                let start = index;
                index += 1;
                while index < lines.len()
                    && !iptv_re.is_match(lines[index])
                    && !uaa_re.is_match(lines[index])
                {
                    index += 1;
                }
                let block = lines[start..index]
                    .iter()
                    .map(|line| (*line).to_owned())
                    .collect::<Vec<_>>();
                if finished_and_old(
                    &block.iter().map(String::as_str).collect::<Vec<_>>(),
                    settings,
                ) {
                    println!("[CLERK] Removing old completed report for {user}");
                    changed = true;
                } else {
                    output.extend(block);
                }
            } else {
                output.push(lines[index].to_owned());
                index += 1;
            }
        }
        let new_text = output.join("\n");
        if changed && new_text != page.text {
            client.edit_page(
                title,
                &new_text,
                &config.summary("Membersihkan laporan lama yang sudah diproses"),
                true,
                page.revision_id,
            )?;
            println!("[SAVE] {title}");
        } else {
            println!("[SKIP] {title} (no changes)");
        }
    }
    Ok(())
}

fn process_blocked_notes(client: &mut WikiClient, config: &Config) -> BotResult<()> {
    let settings = &config.bots.clerk;
    let iptv_re = Regex::new(r"(?i)\{\{\s*(?:vandal-m|penggunavandal)\s*\|\s*([^}|]+)")?;
    let uaa_re = Regex::new(r"(?i)\{\{\s*user-uaa\s*\|\s*([^}|]+)")?;
    let mut blocker_cache: HashMap<String, Option<String>> = HashMap::new();
    for title in &settings.pages {
        let Some(page) = client.get_page(title)? else {
            eprintln!("Skipping missing page: {title}");
            continue;
        };
        let lines: Vec<&str> = page.text.lines().collect();
        let mut output = Vec::new();
        let mut changed = false;
        let mut index = 0;
        while index < lines.len() {
            let Some(user) = iptv_re
                .captures(lines[index])
                .or_else(|| uaa_re.captures(lines[index]))
                .and_then(|capture| capture.get(1))
            else {
                output.push(lines[index].to_owned());
                index += 1;
                continue;
            };
            let user = user.as_str().trim().to_owned();
            let start = index;
            index += 1;
            while index < lines.len()
                && !iptv_re.is_match(lines[index])
                && !uaa_re.is_match(lines[index])
            {
                index += 1;
            }
            let mut block = lines[start..index]
                .iter()
                .map(|line| (*line).to_owned())
                .collect::<Vec<_>>();
            if !has_finished_note(&block, settings) && !has_blocked_note(&block) {
                let normalized_user = user.replace('_', " ").to_lowercase();
                let blocker = if let Some(blocker) = blocker_cache.get(&normalized_user) {
                    blocker.clone()
                } else {
                    let blocker = client.active_blocker(&user)?;
                    blocker_cache.insert(normalized_user, blocker.clone());
                    blocker
                };
                if let Some(blocker) = blocker {
                    block.push(format!(
                        "*:{{{{Clerk-Note-bot}}}} {{{{IPTV|blocked}}}} oleh {blocker}. ~~~~"
                    ));
                    println!("[CLERK] Added blocked note for {user} (blocked by {blocker})");
                    changed = true;
                }
            }
            output.extend(block);
        }
        let new_text = output.join("\n");
        if changed && new_text != page.text {
            client.edit_page(
                title,
                &new_text,
                &config.summary("Menambahkan catatan untuk laporan pengguna yang telah diblokir"),
                true,
                page.revision_id,
            )?;
            println!("[SAVE] {title}");
        } else {
            println!("[SKIP] {title} (no blocked reports to annotate)");
        }
    }
    Ok(())
}

fn has_finished_note(lines: &[String], settings: &bot_common::ClerkConfig) -> bool {
    lines.iter().any(|line| {
        let lower = line.trim().to_lowercase();
        lower.starts_with("*:")
            && settings
                .finish_keywords
                .iter()
                .any(|keyword| lower.contains(&keyword.to_lowercase()))
    })
}

fn has_blocked_note(lines: &[String]) -> bool {
    lines.iter().any(|line| {
        line.to_lowercase()
            .contains("{{clerk-note-bot}} {{iptv|blocked}}")
    })
}

fn finished_and_old(lines: &[&str], settings: &bot_common::ClerkConfig) -> bool {
    finished_report_is_old(
        lines,
        &settings.finish_keywords,
        settings.max_age_hours,
        Utc::now(),
    )
}

fn finished_report_is_old(
    lines: &[&str],
    finish_keywords: &[String],
    max_age_hours: i64,
    now: DateTime<Utc>,
) -> bool {
    let mut latest: Option<DateTime<Utc>> = None;
    for line in lines {
        let lower = line.trim().to_lowercase();
        if !lower.starts_with("*:")
            || !finish_keywords
                .iter()
                .any(|keyword| lower.contains(&keyword.to_lowercase()))
        {
            continue;
        }
        if let Some(timestamp) = latest_indonesian_timestamp(line) {
            latest = Some(latest.map_or(timestamp, |known| known.max(timestamp)));
        }
    }
    latest.is_some_and(|timestamp| now - timestamp >= Duration::hours(max_age_hours))
}

fn process_pph_clerk(client: &mut WikiClient, config: &Config) -> BotResult<()> {
    let settings = &config.bots.clerk;
    let pph_finish_keywords = ["{{selesai", "{{done"];
    let page_template = Regex::new(r"(?i)\{\{\s*page-pph\s*\|\s*([^}|]+)")?;
    let status_template = Regex::new(r"(?i)\{\{\s*status\s*(?:\|[^}]*)?\}\}")?;
    for title in &settings.pages {
        let direction = if title.to_lowercase().contains("/peningkatan") {
            ProtectionDirection::Increase
        } else if title.to_lowercase().contains("/pengurangan") {
            ProtectionDirection::Decrease
        } else {
            continue;
        };
        let Some(page) = client.get_page(title)? else {
            eprintln!("Skipping missing page: {title}");
            continue;
        };
        let sections = split_sections(&page.text, r"^===")?;
        let mut output = Vec::new();
        let mut changed = false;
        for (header, body) in sections {
            let mut block = header.into_iter().collect::<Vec<_>>();
            block.extend(body);
            let already_finished = block.iter().any(|line| {
                let trimmed = line.trim().to_lowercase();
                trimmed.starts_with(':')
                    && pph_finish_keywords
                        .iter()
                        .any(|keyword| trimmed.contains(keyword))
            });
            let target = block
                .iter()
                .find_map(|line| page_template.captures(line))
                .and_then(|capture| capture.get(1))
                .map(|value| value.as_str().trim().to_owned());

            if let Some(target) = target.filter(|_| !already_finished) {
                let logs = client.recent_protection_logs(&target)?;
                if protection_change_completed(&logs, direction, Utc::now()) {
                    let protector = &logs[0].user;
                    block.push(format!(
                        ":{{{{Clerk-Note-bot}}}} {{{{Selesai}}}} oleh {protector}. ~~~~"
                    ));
                    for line in &mut block {
                        if status_template.is_match(line) {
                            *line = status_template
                                .replace(line.as_str(), "{{Status|done}}")
                                .into();
                        }
                    }
                    println!(
                        "[CLERK] Marked {} protection request complete: {target}",
                        direction.label()
                    );
                    changed = true;
                }
            }
            output.extend(block);
        }
        let new_text = output.join("\n");
        if changed && new_text != page.text {
            client.edit_page(
                title,
                &new_text,
                &config.summary("Menambahkan catatan pada laporan"),
                false,
                page.revision_id,
            )?;
            println!("[SAVE] {title}");
        }
    }
    Ok(())
}

#[derive(Clone, Copy)]
enum ProtectionDirection {
    Increase,
    Decrease,
}

impl ProtectionDirection {
    fn label(self) -> &'static str {
        match self {
            Self::Increase => "increased",
            Self::Decrease => "reduced",
        }
    }
}

fn protection_change_completed(
    logs: &[ProtectionLogEntry],
    direction: ProtectionDirection,
    now: DateTime<Utc>,
) -> bool {
    let Some(latest) = logs.first() else {
        return false;
    };
    let current_level = effective_protection_level(latest, now);
    let previous_level = logs.get(1).map_or(0, |previous| {
        effective_protection_level(previous, latest.timestamp)
    });
    match direction {
        ProtectionDirection::Increase => current_level > previous_level,
        ProtectionDirection::Decrease => current_level < previous_level,
    }
}

fn effective_protection_level(log: &ProtectionLogEntry, at: DateTime<Utc>) -> u8 {
    if log.action.eq_ignore_ascii_case("unprotect")
        || log.expiry.as_deref().is_some_and(|expiry| {
            expiry != "infinity"
                && DateTime::parse_from_rfc3339(expiry)
                    .is_ok_and(|expiry| expiry.with_timezone(&Utc) <= at)
        })
    {
        return 0;
    }
    match log.level.as_deref().map(str::to_lowercase).as_deref() {
        Some("autoconfirmed") => 1,
        Some("extendedconfirmed") => 2,
        Some("sysop") => 3,
        _ => 0,
    }
}

#[cfg(test)]
mod protection_tests {
    use super::{ProtectionDirection, protection_change_completed};
    use bot_common::ProtectionLogEntry;
    use chrono::{DateTime, Utc};

    fn entry(
        action: &str,
        level: Option<&str>,
        expiry: Option<&str>,
        timestamp: &str,
    ) -> ProtectionLogEntry {
        ProtectionLogEntry {
            action: action.to_owned(),
            user: "Admin".to_owned(),
            level: level.map(str::to_owned),
            expiry: expiry.map(str::to_owned),
            timestamp: DateTime::parse_from_rfc3339(timestamp)
                .unwrap()
                .with_timezone(&Utc),
        }
    }

    #[test]
    fn increase_requests_complete_only_when_latest_level_is_higher_and_active() {
        let now = Utc::now();
        let previous = entry(
            "protect",
            Some("autoconfirmed"),
            Some("infinity"),
            "2026-01-01T00:00:00Z",
        );
        let increased = entry(
            "modify",
            Some("extendedconfirmed"),
            Some("infinity"),
            "2026-02-01T00:00:00Z",
        );
        let expired = entry(
            "modify",
            Some("sysop"),
            Some("2026-02-02T00:00:00Z"),
            "2026-02-01T00:00:00Z",
        );

        assert!(protection_change_completed(
            &[increased, previous.clone()],
            ProtectionDirection::Increase,
            now
        ));
        assert!(!protection_change_completed(
            &[expired, previous],
            ProtectionDirection::Increase,
            now
        ));
    }

    #[test]
    fn decrease_requests_complete_on_a_lower_level_or_unprotection() {
        let now = Utc::now();
        let previous = entry(
            "protect",
            Some("sysop"),
            Some("infinity"),
            "2026-01-01T00:00:00Z",
        );
        let reduced = entry(
            "modify",
            Some("extendedconfirmed"),
            Some("infinity"),
            "2026-02-01T00:00:00Z",
        );
        let unprotected = entry("unprotect", None, None, "2026-02-02T00:00:00Z");

        assert!(protection_change_completed(
            &[reduced, previous.clone()],
            ProtectionDirection::Decrease,
            now
        ));
        assert!(protection_change_completed(
            &[unprotected, previous],
            ProtectionDirection::Decrease,
            now
        ));
        assert!(!protection_change_completed(
            &[],
            ProtectionDirection::Decrease,
            now
        ));
    }
}

fn tick(client: &mut WikiClient, config: &Config) -> BotResult<()> {
    process_reports(client, config)?;
    process_blocked_notes(client, config)?;
    process_pph_clerk(client, config)
}

fn main() -> BotResult<()> {
    let config = Config::load()?;
    let mut client = WikiClient::login(&config.wiki)?;
    println!("Clerk bot started");
    loop {
        if let Err(error) = tick(&mut client, &config) {
            eprintln!("Clerk cycle failed: {error}");
        }
        thread::sleep(SleepDuration::from_secs(config.bots.clerk.interval_seconds));
    }
}

#[cfg(test)]
mod tests {
    use super::{finished_report_is_old, has_blocked_note};
    use chrono::{TimeZone, Utc};

    #[test]
    fn detects_existing_blocked_note_case_insensitively() {
        assert!(has_blocked_note(&[
            "*:{{Clerk-Note-bot}} {{IPTV|blocked}} oleh Example. ~~~~".to_owned()
        ]));
        assert!(!has_blocked_note(&[
            "*:{{Clerk-Note-bot}} {{Selesai}}".to_owned()
        ]));
    }

    #[test]
    fn blocked_reports_are_removed_only_after_the_completion_note_is_12_hours_old() {
        let now = Utc.with_ymd_and_hms(2026, 12, 22, 10, 0, 0).unwrap();
        let keywords = vec!["{{iptv|blocked".to_owned()];
        let recent =
            ["*:{{Clerk-Note-bot}} {{IPTV|blocked}} oleh Admin. 22.01, 21 Desember 2026 (UTC)"];
        let old =
            ["*:{{Clerk-Note-bot}} {{IPTV|blocked}} oleh Admin. 21.59, 21 Desember 2026 (UTC)"];

        assert!(!finished_report_is_old(&recent, &keywords, 12, now));
        assert!(finished_report_is_old(&old, &keywords, 12, now));
    }
}
