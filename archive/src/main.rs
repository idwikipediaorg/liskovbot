use bot_common::{
    BotResult, Config, WikiClient, format_sections, latest_indonesian_timestamp, split_sections,
};
use chrono::{DateTime, Datelike, Duration, Utc};
use regex::Regex;
use std::collections::BTreeMap;
use std::thread;
use std::time::Duration as SleepDuration;

fn archive_pph(client: &mut WikiClient, config: &Config) -> BotResult<()> {
    let settings = &config.bots.archive.pph;
    let status_re = Regex::new(r"(?i)\{\{\s*status\s*\|\s*([^}|]+)")?;
    for subpage in &settings.subpages {
        let title = format!("{}/{}", settings.base_page, subpage);
        let Some(page) = client.get_page(&title)? else {
            eprintln!("Skipping missing page: {title}");
            continue;
        };
        let sections = split_sections(&page.text, r"^===\s*.+?\s*===$")?;
        let mut archived: BTreeMap<i32, Vec<String>> = BTreeMap::new();
        let mut remaining = Vec::new();
        for (header, body) in sections {
            let body_text = body.join("\n");
            let status = status_re
                .captures_iter(&body_text)
                .filter_map(|capture| capture.get(1))
                .map(|value| normalize(value.as_str()))
                .find(|value| !value.is_empty());
            let Some(status) = status else {
                remaining.push((header, body));
                continue;
            };
            if settings
                .status_blacklist
                .iter()
                .any(|value| normalize(value) == status)
                || !settings
                    .status_whitelist
                    .iter()
                    .any(|value| normalize(value) == status)
            {
                remaining.push((header, body));
                continue;
            }
            let timestamp = latest_indonesian_timestamp(&body_text);
            if !section_timestamp_is_old_enough(timestamp, settings.minimum_age_hours, Utc::now()) {
                remaining.push((header, body));
                continue;
            }
            let year = timestamp
                .expect("old-enough PPH sections must have a timestamp")
                .year();
            let block = header
                .iter()
                .cloned()
                .chain(body.iter().cloned())
                .collect::<Vec<_>>()
                .join("\n");
            archived.entry(year).or_default().push(block);
            println!(
                "[ARCHIVE] [{subpage}] {status}: {}",
                header.as_deref().unwrap_or("")
            );
        }
        let moved_sections = !archived.is_empty();
        for (year, blocks) in archived {
            let archive_title = format!("{title}{}{year}", settings.archive_subpath);
            let archived_text = blocks.join("\n\n");
            let existing = client.get_page(&archive_title)?;
            let (new_text, revision_id) = if let Some(archive_page) = existing {
                (
                    format!("{}\n\n{}", archive_page.text.trim_end(), archived_text),
                    archive_page.revision_id,
                )
            } else {
                (
                    format!(
                        "{{{{Arsip|{title}}}}}\n----\n__ARCHIVEDTALK__\n__NOINDEX__\n\n{archived_text}"
                    ),
                    None,
                )
            };
            client.edit_page(
                &archive_title,
                &new_text,
                &config.summary("Menambahkan permohonan yang telah diproses"),
                true,
                revision_id,
            )?;
        }
        let new_text = format_sections(&remaining);
        if moved_sections && new_text != page.text {
            client.edit_page(
                &title,
                new_text.trim(),
                &config.summary("Memindahkan permohonan yang telah diproses ke arsip"),
                true,
                page.revision_id,
            )?;
        }
    }
    Ok(())
}

fn section_timestamp_is_old_enough(
    timestamp: Option<DateTime<Utc>>,
    minimum_age_hours: i64,
    now: DateTime<Utc>,
) -> bool {
    timestamp.is_some_and(|timestamp| now - timestamp >= Duration::hours(minimum_age_hours))
}

fn archive_ppp(client: &mut WikiClient, config: &Config) -> BotResult<()> {
    let settings = &config.bots.archive.ppp;
    let Some(page) = client.get_page(&settings.base_page)? else {
        eprintln!("Skipping missing page: {}", settings.base_page);
        return Ok(());
    };
    let sections = split_sections(&page.text, r"^(==+\s*.+?\s*==+)$")?;
    let marker = settings.section_whitelist.to_lowercase();
    let mut archived: BTreeMap<i32, Vec<String>> = BTreeMap::new();
    let mut remaining = Vec::new();
    for (header, body) in sections {
        let body_text = body.join("\n");
        let is_resolved = header.is_some()
            && header
                .iter()
                .chain(body.iter())
                .any(|line| line.to_lowercase().contains(&marker));
        if !is_resolved {
            remaining.push((header, body));
            continue;
        }
        let timestamp = latest_indonesian_timestamp(&body_text);
        if !section_timestamp_is_old_enough(timestamp, settings.minimum_age_hours, Utc::now()) {
            remaining.push((header, body));
            continue;
        }
        let year = timestamp
            .expect("old-enough PPP sections must have a timestamp")
            .year();
        let block = header
            .iter()
            .cloned()
            .chain(body.iter().cloned())
            .collect::<Vec<_>>()
            .join("\n");
        archived.entry(year).or_default().push(block);
        println!(
            "[ARCHIVE] [PPP] {}",
            header.as_deref().unwrap_or("(section without heading)")
        );
    }
    let moved_sections = !archived.is_empty();
    for (year, blocks) in archived {
        let archive_title = format!("{}{}{year}", settings.base_page, settings.archive_subpath);
        let archived_text = blocks.join("\n\n");
        let existing = client.get_page(&archive_title)?;
        let (new_text, revision_id) = if let Some(archive_page) = existing {
            (
                format!("{}\n\n{}", archive_page.text.trim_end(), archived_text),
                archive_page.revision_id,
            )
        } else {
            (
                format!(
                    "{{{{Arsip|{}}}}}\n----\n__ARCHIVEDTALK__\n__NOINDEX__\n\n{archived_text}",
                    settings.base_page
                ),
                None,
            )
        };
        client.edit_page(
            &archive_title,
            &new_text,
            &config.summary(&format!(
                "Menambahkan {} permintaan perhatian pengurus yang telah diproses",
                blocks.len()
            )),
            true,
            revision_id,
        )?;
    }
    let new_text = format_sections(&remaining);
    if moved_sections && new_text != page.text {
        client.edit_page(
            &settings.base_page,
            new_text.trim(),
            &config.summary("Memindahkan permintaan perhatian pengurus yang telah diproses"),
            true,
            page.revision_id,
        )?;
    }
    Ok(())
}

fn normalize(value: &str) -> String {
    value
        .replace('\u{00a0}', " ")
        .replace('\u{200b}', "")
        .trim()
        .to_lowercase()
}

fn tick(client: &mut WikiClient, config: &Config) -> BotResult<()> {
    archive_ppp(client, config)?;
    archive_pph(client, config)
}

fn main() -> BotResult<()> {
    let config = Config::load()?;
    let mut client = WikiClient::login(&config.wiki)?;
    println!("Archive bot started");
    loop {
        if let Err(error) = tick(&mut client, &config) {
            eprintln!("Archive cycle failed: {error}");
        }
        thread::sleep(SleepDuration::from_secs(
            config
                .bots
                .archive
                .ppp
                .interval_minutes
                .max(1)
                .saturating_mul(60)
                .min(
                    config
                        .bots
                        .archive
                        .pph
                        .poll_interval_seconds()
                        .ok_or("bots.archive.pph.interval_minutes or interval_seconds must be set")?
                        .max(1),
                ),
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::section_timestamp_is_old_enough;
    use chrono::{Duration, TimeZone, Utc};

    #[test]
    fn archiving_requires_a_timestamp_at_least_twelve_hours_old() {
        let now = Utc.with_ymd_and_hms(2026, 12, 22, 10, 0, 0).unwrap();
        assert!(!section_timestamp_is_old_enough(None, 12, now));
        assert!(!section_timestamp_is_old_enough(
            Some(now - Duration::hours(11) - Duration::minutes(59)),
            12,
            now
        ));
        assert!(section_timestamp_is_old_enough(
            Some(now - Duration::hours(12)),
            12,
            now
        ));
    }
}
