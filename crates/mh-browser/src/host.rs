use std::path::Path;
use std::sync::Mutex;
use std::time::Duration;

use serde_json::{Value, json};
use tokio::process::Command;
use tokio::sync::mpsc::UnboundedSender;
use tokio::{fs, io};

use crate::cdp::Cdp;
use crate::error::{Error, Result};
use crate::layout::Slot;
use crate::process::{self, Output, Process};
use crate::programs::Programs;
use crate::slack;

const CLOSING: Duration = Duration::from_secs(1);

const FLAGS: [&str; 15] = [
    "--remote-debugging-pipe",
    "--disable-blink-features=BackgroundFetch",
    "--no-first-run",
    "--no-default-browser-check",
    "--no-startup-window",
    "--restore-last-session",
    "--hide-crash-restore-bubble",
    "--password-store=basic",
    "--force-device-scale-factor=1",
    "--disable-gpu",
    "--disable-search-engine-choice-screen",
    "--disable-features=MediaRouter",
    "--disable-component-update",
    "--noerrdialogs",
    "--ozone-platform=x11",
];

const NO_AUTO_REPEAT: &str = "60000";
const NO_PRELOADING: u8 = 2;

pub struct Host {
    pub cdp: Cdp,
    pub display: String,
    processes: Mutex<Option<(Process, Process)>>,
}

impl Host {
    pub async fn start(
        programs: &Programs,
        dir: &Path,
        paused: UnboundedSender<Value>,
    ) -> Result<Self> {
        let profile = dir.join("profile");
        let run_dir = dir.join("run");
        fs::create_dir_all(&run_dir).await?;
        settle_preferences(&profile).await?;
        let lock = run_dir.join("browser.lock");

        let mut framebuffer = None;
        let (display, name) = Process::start(
            "Xvfb",
            process::display(&programs.xvfb, &lock)
                .args(["-displayfd", "1", "-screen", "0"])
                .arg(Slot::screen())
                .args(["-shmem", "-noreset", "-nolisten", "tcp"])
                .args(["-ardelay", NO_AUTO_REPEAT]),
            Output::Stdout,
            |line| {
                if let Some(id) = line.strip_prefix("screen 0 shmid ") {
                    framebuffer = Some(id.to_owned());
                }
                line.trim().parse::<u32>().ok().map(|n| format!(":{n}"))
            },
        )
        .await?;
        free_on_exit(framebuffer).await;
        let talking = Process::talk(
            process::browser(&programs.browser, &lock)
                .arg(format!("--user-data-dir={}", profile.display()))
                .args(FLAGS)
                .env("DISPLAY", &name)
                .env("DBUS_SESSION_BUS_ADDRESS", "disabled:"),
        );
        let (browser, pipe) = match talking {
            Ok(talking) => talking,
            Err(error) => {
                display.finish().await;
                return Err(error);
            }
        };
        let cdp = Cdp::connect(pipe, paused);
        if let Err(error) = watch(&cdp).await {
            let (last_words, ()) = tokio::join!(browser.last_words(), display.finish());
            return Err(match error {
                Error::Gone => Error::Start("the browser", last_words),
                error => error,
            });
        }
        Ok(Self {
            cdp,
            display: name,
            processes: Mutex::new(Some((browser, display))),
        })
    }

    pub async fn stop(&self) {
        let processes = self.processes.lock().unwrap().take();
        let Some((browser, display)) = processes else {
            return;
        };
        let close = self.cdp.call(None, "Browser.close", json!({}));
        if let Ok(Ok(_)) = tokio::time::timeout(CLOSING, close).await {
            tokio::join!(browser.finish_closing(), display.finish());
        } else {
            tokio::join!(browser.finish(), display.finish());
        }
    }
}

async fn free_on_exit(framebuffer: Option<String>) {
    let Some(id) = framebuffer else {
        return tracing::warn!("Xvfb did not name its framebuffer, so its memory will outlive it");
    };
    match Command::new("ipcrm").args(["-m", &id]).status().await {
        Ok(status) if status.success() => {}
        failed => tracing::warn!(?failed, id, "the framebuffer's memory will outlive Xvfb"),
    }
}

async fn watch(cdp: &Cdp) -> Result<()> {
    let filter = json!({ "patterns": [{ "urlPattern": slack::REQUESTS }] });
    cdp.call(None, "Fetch.enable", filter).await?;
    let discover = json!({ "discover": true });
    cdp.call(None, "Target.setDiscoverTargets", discover)
        .await?;
    Ok(())
}

async fn settle_preferences(profile: &Path) -> Result<()> {
    let defaults = profile.join("Default");
    let path = defaults.join("Preferences");
    let mut preferences = match fs::read(&path).await {
        Ok(saved) => serde_json::from_slice(&saved).unwrap_or_else(|error| {
            tracing::warn!(%error, "the browser's preferences are damaged, starting with new ones");
            first_preferences()
        }),
        Err(error) if error.kind() == io::ErrorKind::NotFound => first_preferences(),
        Err(error) => return Err(error.into()),
    };
    preferences["net"]["network_prediction_options"] = NO_PRELOADING.into();
    fs::create_dir_all(&defaults).await?;
    fs::write(path, preferences.to_string()).await?;
    Ok(())
}

fn first_preferences() -> Value {
    json!({
        "credentials_enable_service": false,
        "download": { "prompt_for_download": false },
        "translate": { "enabled": false },
        "profile": {
            "password_manager_enabled": false,
            "default_content_setting_values": { "notifications": 2 }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn preloading_stays_off_and_the_owner_keeps_the_other_preferences() {
        let profile = std::env::temp_dir().join(format!("mh-preferences-{}", std::process::id()));
        let path = profile.join("Default/Preferences");
        let saved = async || {
            settle_preferences(&profile).await.unwrap();
            serde_json::from_slice::<Value>(&fs::read(&path).await.unwrap()).unwrap()
        };
        let mut preferences = saved().await;
        assert_eq!(preferences["net"]["network_prediction_options"], 2);
        assert_eq!(preferences["translate"]["enabled"], false);
        preferences["net"]["network_prediction_options"] = 0.into();
        preferences["translate"]["enabled"] = true.into();
        fs::write(&path, preferences.to_string()).await.unwrap();
        let preferences = saved().await;
        assert_eq!(preferences["net"]["network_prediction_options"], 2);
        assert_eq!(preferences["translate"]["enabled"], true);
        fs::remove_dir_all(profile).await.unwrap();
    }
}
