use bot_common::{BotResult, Config, WikiClient};
use chrono::{Duration, Utc};
use std::thread;
use std::time::Duration as SleepDuration;

fn is_vandalism_revert(comment: &str, config: &bot_common::DefconConfig) -> bool {
    let comment = comment.to_lowercase();
    if config
        .not_vandalism_keywords
        .iter()
        .any(|keyword| comment.contains(&keyword.to_lowercase()))
    {
        return false;
    }
    config
        .vandalism_keywords
        .iter()
        .any(|keyword| comment.contains(&keyword.to_lowercase()))
}

fn level_from_rpm(rpm: f64) -> u8 {
    if rpm <= 0.24 {
        5
    } else if rpm <= 0.34 {
        4
    } else if rpm <= 0.59 {
        3
    } else if rpm <= 0.69 {
        2
    } else {
        1
    }
}

fn update_defcon(client: &mut WikiClient, config: &Config) -> BotResult<()> {
    let settings = &config.bots.defcon;
    let now = Utc::now();
    let start = now - Duration::minutes(settings.interval_minutes);
    let comments = client.recent_edit_comments(
        &now.to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
        &start.to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
    )?;
    let reverts = comments
        .iter()
        .filter(|comment| is_vandalism_revert(comment, settings))
        .count();
    let rpm = reverts as f64 / settings.interval_minutes as f64;
    let level = level_from_rpm(rpm);
    let text = settings
        .template
        .replace("{level}", &level.to_string())
        .replace("{rpm}", &format!("{rpm:.2}"));

    let Some(page) = client.get_page(&settings.target_page)? else {
        eprintln!(
            "DEFCON page {} does not exist; creating it",
            settings.target_page
        );
        client.edit_page(
            &settings.target_page,
            &text,
            &config.summary(&format!(
                "Memperbarui DEFCON: {rpm:.2} RPM • DEFCON {level}"
            )),
            true,
            None,
        )?;
        return Ok(());
    };
    if page.text.trim() == text.trim() {
        println!("[INFO] DEFCON is unchanged: level {level} ({rpm:.2} RPM)");
        return Ok(());
    }
    client.edit_page(
        &settings.target_page,
        &text,
        &config.summary(&format!(
            "Memperbarui DEFCON: {rpm:.2} RPM • DEFCON {level}"
        )),
        true,
        page.revision_id,
    )?;
    println!("[SAVE] DEFCON level {level} ({rpm:.2} RPM), {reverts} matching edits");
    Ok(())
}

fn main() -> BotResult<()> {
    let config = Config::load()?;
    let mut client = WikiClient::login(&config.wiki)?;
    println!("DEFCON bot started");
    loop {
        if let Err(error) = update_defcon(&mut client, &config) {
            eprintln!("DEFCON update failed: {error}");
        }
        thread::sleep(SleepDuration::from_secs(
            config.bots.defcon.interval_minutes.max(1) as u64 * 60,
        ));
    }
}
