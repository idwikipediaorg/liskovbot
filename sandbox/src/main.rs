use bot_common::{BotResult, Config, WikiClient};
use chrono::{Duration, Utc};
use std::thread;
use std::time::Duration as SleepDuration;

const CLEAN_SANDBOX_TEXT: &str =
    "<!-- Silahkan gunakan bak pasir ini. Halaman akan dibersihkan secara otomatis oleh bot -->";

fn should_clean_sandbox(
    latest_text: &str,
    latest_timestamp: chrono::DateTime<Utc>,
    minimum_age_minutes: i64,
    now: chrono::DateTime<Utc>,
) -> bool {
    latest_text.trim() != CLEAN_SANDBOX_TEXT
        && now - latest_timestamp >= Duration::minutes(minimum_age_minutes)
}

fn clean_sandbox(client: &mut WikiClient, config: &Config) -> BotResult<()> {
    let settings = &config.bots.sandbox;
    let revisions = client.get_recent_revisions(&settings.page, 1)?;
    let Some(latest) = revisions.first() else {
        eprintln!("Sandbox page does not exist: {}", settings.page);
        return Ok(());
    };
    let now = Utc::now();
    if !should_clean_sandbox(
        &latest.text,
        latest.timestamp,
        settings.minimum_age_minutes,
        now,
    ) {
        return Ok(());
    }

    let latest_revision_id = latest.revision_id;
    client.edit_page(
        &settings.page,
        CLEAN_SANDBOX_TEXT,
        &config.summary("Membersihkan bak pasir"),
        false,
        Some(latest_revision_id),
    )?;
    println!("[SANDBOX] Replaced stale revision {latest_revision_id} with the clean notice");
    Ok(())
}

fn main() -> BotResult<()> {
    let config = Config::load()?;
    let mut client = WikiClient::login(&config.wiki)?;
    println!("Sandbox cleaner started for {}", config.bots.sandbox.page);
    loop {
        if let Err(error) = clean_sandbox(&mut client, &config) {
            eprintln!("Sandbox cleaner cycle failed: {error}");
        }
        thread::sleep(SleepDuration::from_secs(
            config
                .bots
                .sandbox
                .poll_interval_seconds()
                .ok_or("bots.sandbox.interval_minutes or interval_seconds must be set")?
                .max(1),
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::{CLEAN_SANDBOX_TEXT, should_clean_sandbox};
    use chrono::{Duration, TimeZone, Utc};

    #[test]
    fn cleans_nonstandard_content_only_after_threshold() {
        let now = Utc.with_ymd_and_hms(2026, 12, 22, 10, 0, 0).unwrap();
        assert!(should_clean_sandbox(
            "user sandbox content",
            now - Duration::minutes(16),
            15,
            now
        ));
        assert!(!should_clean_sandbox(
            "user sandbox content",
            now - Duration::minutes(14),
            15,
            now
        ));
    }

    #[test]
    fn does_not_edit_when_page_already_has_clean_notice() {
        let now = Utc.with_ymd_and_hms(2026, 12, 22, 10, 0, 0).unwrap();
        assert!(!should_clean_sandbox(
            CLEAN_SANDBOX_TEXT,
            now - Duration::minutes(30),
            15,
            now
        ));
    }
}
