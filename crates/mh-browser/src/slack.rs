use serde_json::Value;
use url::{Host, Origin, Url};

pub const REQUESTS: &str = "*slack.com*";

pub const REFUSE_SCRIPT: &str = r"if (/(^|\.)slack\.com\.?$/.test(document.domain)) throw new Error('only the owner can act on Slack');";

pub fn is_slack(url: &str) -> bool {
    host(url).is_some_and(|host| host == "slack.com" || host.ends_with(".slack.com"))
}

pub fn is_elsewhere(url: &str) -> bool {
    Url::parse(url).is_ok() && !is_slack(url)
}

pub fn calls_api(url: &str) -> bool {
    let Ok(parsed) = Url::parse(url) else {
        return true;
    };
    let first = parsed.path().split('/').find(|part| !part.is_empty());
    first.is_some_and(|part| part.eq_ignore_ascii_case("api") || part.contains('%'))
        || host(url).as_deref() == Some("hooks.slack.com")
}

pub fn sender(headers: &Value) -> Option<&str> {
    let sender = headers["Origin"].as_str().or(headers["Referer"].as_str());
    sender.filter(|sender| *sender != "null")
}

fn host(url: &str) -> Option<String> {
    match Url::parse(url).ok()?.origin() {
        Origin::Tuple(_, Host::Domain(host), _) => Some(host.trim_end_matches('.').to_owned()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn slack_is_its_domain_and_every_subdomain() {
        for url in [
            "https://slack.com/",
            "https://app.slack.com/client/T1/C1",
            "https://APP.Slack.com",
            "https://app.slack.com.:443/",
            "http://user@files.slack.com/a",
            "wss://wss-primary.slack.com/?token=x",
            "blob:https://app.slack.com/3f1c",
        ] {
            assert!(is_slack(url), "{url}");
        }
        for url in [
            "https://notslack.com/",
            "https://slack.com.example.com/",
            "https://example.com/?to=https://slack.com/",
            "https://example.com/slack.com",
            "about:blank",
            "null",
            "",
        ] {
            assert!(!is_slack(url), "{url}");
        }
    }

    #[test]
    fn an_address_that_cannot_be_read_is_not_elsewhere() {
        assert!(is_elsewhere("https://example.com/?to=slack.com"));
        assert!(!is_elsewhere("https://slack.com/"));
        assert!(!is_elsewhere("https://slack.com:99999/"));
    }

    #[test]
    fn the_api_and_the_webhooks_are_not_pages() {
        assert!(!calls_api("https://app.slack.com/client/T1/C1"));
        assert!(!calls_api("https://slack.com/apis"));
        for url in [
            "https://slack.com/api/chat.postMessage?text=hi",
            "https://slack.com//API/chat.postMessage",
            "https://slack.com/x/../api/chat.postMessage",
            "https://slack.com/%61pi/chat.postMessage",
            "https://hooks.slack.com/services/T1/B1/x",
        ] {
            assert!(calls_api(url), "{url}");
        }
    }

    #[test]
    fn the_sender_is_the_origin_and_only_without_it_the_referrer() {
        let both = json!({ "Origin": "https://a.test", "Referer": "https://app.slack.com/" });
        assert_eq!(sender(&both), Some("https://a.test"));
        let hidden = json!({ "Origin": "null", "Referer": "https://app.slack.com/" });
        assert_eq!(sender(&hidden), None);
        let referrer = json!({ "Referer": "https://app.slack.com/" });
        assert_eq!(sender(&referrer), Some("https://app.slack.com/"));
        assert_eq!(sender(&json!({})), None);
    }
}
