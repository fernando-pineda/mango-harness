use std::collections::BTreeSet;
use std::path::Path;
use std::time::Duration;

use anyhow::{Context, bail};
use mh_client::{Config, Endpoint};
use mh_protocol::envelope::ClientKind;
use mh_protocol::journeys::{Comment, Journey, State};
use percent_encoding::{NON_ALPHANUMERIC, utf8_percent_encode};
use serde_json::Value;
use ureq::unversioned::multipart::Form;

use crate::retry::{Budget, is_transient_http_status, is_transient_ureq};

const CONNECT_LIMIT: Duration = Duration::from_secs(10);
const REPLY_LIMIT: Duration = Duration::from_secs(120);

pub fn publish(id: &str, file: &Path) -> anyhow::Result<String> {
    let endpoint = Config::load(ClientKind::Cli)?.endpoint;
    let shown = file.display();
    let text = std::fs::read_to_string(file).with_context(|| format!("cannot read {shown}"))?;
    let captures = captures(&text).with_context(|| format!("{shown} is not valid JSON"))?;
    let folder = file.parent().unwrap_or(Path::new(""));
    let files: Vec<(String, std::path::PathBuf)> = captures
        .iter()
        .map(|capture| {
            let path = folder.join(capture);
            if !path.is_file() {
                bail!("cannot read the capture {}", path.display());
            }
            Ok((capture.clone(), path))
        })
        .collect::<anyhow::Result<_>>()?;
    let journey = send(&endpoint, id, &text, &files)?;
    Ok(format!(
        "Published \"{}\". Screens: {}. The owner reviews it in Journeys.",
        journey.title,
        journey.screens.len()
    ))
}

pub fn comments(state: &State, id: &str, all: bool) -> anyhow::Result<String> {
    let mut journeys = state.journeys.iter();
    let journey = journeys
        .find(|journey| journey.id == id)
        .with_context(|| unknown(state, id))?;
    let resolved = journey.comments.iter().filter(|c| c.resolved).count();
    let mut head = format!(
        "\"{}\". Open comments: {}.",
        journey.title,
        journey.comments.len() - resolved
    );
    if resolved > 0 {
        head += &format!(" Resolved: {resolved}.");
        head += if all { "" } else { " See them with --all." };
    }
    let shown = journey.comments.iter().filter(|c| all || !c.resolved);
    let threads = shown.map(|comment| thread(journey, comment));
    Ok(std::iter::once(head)
        .chain(threads)
        .collect::<Vec<_>>()
        .join("\n\n"))
}

fn unknown(state: &State, id: &str) -> String {
    let known = state.journeys.iter();
    let known: Vec<_> = known.map(|j| format!("{} ({})", j.id, j.title)).collect();
    if known.is_empty() {
        return "there are no journeys".to_owned();
    }
    format!("there is no journey {id}. There are: {}", known.join(", "))
}

fn thread(journey: &Journey, comment: &Comment) -> String {
    let state = if comment.resolved { "  resolved" } else { "" };
    let targets = comment.target_screens();
    let place = if comment.bulk || targets.len() > 1 {
        let names: Vec<String> = targets
            .into_iter()
            .map(|id| match journey.screens.iter().find(|s| s.id == id) {
                Some(screen) => format!("{} ({})", screen.id, screen.title),
                None => format!("{id}, no longer in the journey"),
            })
            .collect();
        format!("screens {}", names.join(", "))
    } else {
        let mut screens = journey.screens.iter();
        match screens.find(|screen| screen.id == comment.screen) {
            Some(screen) => format!(
                "screen {} ({}), {:.0}% from the left, {:.0}% from the top",
                screen.id,
                screen.title,
                comment.pin_x * 100.0,
                comment.pin_y * 100.0
            ),
            None => format!("screen {}, no longer in the journey", comment.screen),
        }
    };
    let said = |author: &str, by_agent: bool, body: &str| {
        let author = if by_agent { author } else { "owner" };
        format!("  {author}: {}", body.replace('\n', "\n    "))
    };
    let first = said(&comment.author, comment.by_agent, &comment.body);
    let replies = comment.replies.iter();
    let replies = replies.map(|reply| said(&reply.author, reply.by_agent, &reply.body));
    let head = format!("{}{state}  {place}", comment.id);
    [head, first]
        .into_iter()
        .chain(replies)
        .collect::<Vec<_>>()
        .join("\n")
}

fn captures(journey: &str) -> serde_json::Result<BTreeSet<String>> {
    let journey: Value = serde_json::from_str(journey)?;
    let screens = journey["screens"].as_object().into_iter().flatten();
    let paths = screens.flat_map(|(_, screen)| [&screen["dark"], &screen["light"]]);
    Ok(paths
        .filter_map(|path| path.as_str().map(str::to_owned))
        .collect())
}

fn send(
    endpoint: &Endpoint,
    id: &str,
    text: &str,
    files: &[(String, std::path::PathBuf)],
) -> anyhow::Result<Journey> {
    let id = utf8_percent_encode(id, NON_ALPHANUMERIC);
    let url = endpoint.url(&format!("/v1/journeys/{id}"));
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .http_status_as_error(false)
        .timeout_connect(Some(CONNECT_LIMIT))
        .timeout_recv_response(Some(REPLY_LIMIT))
        .build()
        .into();
    let mut budget = Budget::start();
    loop {
        let mut form = Form::new().text("journey", text);
        for (capture, path) in files {
            form = form
                .file(capture, path)
                .with_context(|| format!("cannot read the capture {}", path.display()))?;
        }
        let response = agent
            .put(&url)
            .header("Authorization", format!("Bearer {}", endpoint.token))
            .send(form);
        match response {
            Ok(mut response) => {
                let status = response.status();
                let body = match response.body_mut().read_to_string() {
                    Ok(body) => body,
                    Err(error) => {
                        let transient = is_transient_ureq(&error);
                        let wrapped = anyhow::Error::from(error)
                            .context(format!("interrupted answer from {}", endpoint.url));
                        if transient && let Some(delay) = budget.next_delay() {
                            std::thread::sleep(delay);
                            continue;
                        }
                        return Err(wrapped);
                    }
                };
                if status.is_success() {
                    return Ok(serde_json::from_str(body.trim())?);
                }
                let err = match body.trim() {
                    "" => anyhow::anyhow!("the daemon answered {status}"),
                    reason => anyhow::anyhow!("{reason}"),
                };
                if is_transient_http_status(status.as_u16())
                    && let Some(delay) = budget.next_delay()
                {
                    std::thread::sleep(delay);
                    continue;
                }
                return Err(err);
            }
            Err(error) => {
                let transient = is_transient_ureq(&error);
                let wrapped =
                    anyhow::Error::from(error).context(format!("no answer from {}", endpoint.url));
                if transient && let Some(delay) = budget.next_delay() {
                    std::thread::sleep(delay);
                    continue;
                }
                return Err(wrapped);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use mh_protocol::journeys::{JourneyStatus, Platform, Reply, Screen};

    use super::*;

    fn state() -> State {
        let comment = |id: &str, screen: &str, body: &str, resolved, replies| Comment {
            id: id.to_owned(),
            screen: screen.to_owned(),
            screens: Vec::new(),
            pin_x: 0.404,
            pin_y: 0.1,
            bulk: false,
            author: String::new(),
            body: body.to_owned(),
            at: 0,
            resolved,
            replies,
            by_agent: false,
            delivered: true,
        };
        let reply = |author: &str, body: &str| Reply {
            author: author.to_owned(),
            body: body.to_owned(),
            at: 0,
            by_agent: !author.is_empty(),
            delivered: true,
        };
        let answered = vec![reply("Iris", "I move it up"), reply("", "Thanks")];
        State {
            journeys: vec![Journey {
                id: "sign-in".to_owned(),
                title: "Sign in".to_owned(),
                platform: Platform::Mobile,
                status: JourneyStatus::Review,
                updated_at: 0,
                screens: vec![Screen {
                    id: "form".to_owned(),
                    title: "Form".to_owned(),
                    subtitle: String::new(),
                    dark: None,
                    light: None,
                    next_label: None,
                    dark_size: None,
                    light_size: None,
                }],
                branches: Vec::new(),
                comments: vec![
                    comment(
                        "c-1",
                        "form",
                        "The button is cut\nand grey",
                        false,
                        answered,
                    ),
                    comment("c-2", "form", "Wrong logo", true, vec![]),
                    comment("c-3", "help", "Shorter", false, vec![]),
                ],
                published_by: None,
            }],
        }
    }

    #[test]
    fn an_agent_reads_where_each_open_comment_is_and_what_was_said() {
        let expected = "\"Sign in\". Open comments: 2. Resolved: 1. See them with --all.

c-1  screen form (Form), 40% from the left, 10% from the top
  owner: The button is cut
    and grey
  Iris: I move it up
  owner: Thanks

c-3  screen help, no longer in the journey
  owner: Shorter";
        assert_eq!(comments(&state(), "sign-in", false).unwrap(), expected);
    }

    #[test]
    fn the_resolved_comments_show_on_request() {
        let all = comments(&state(), "sign-in", true).unwrap();
        assert!(all.starts_with("\"Sign in\". Open comments: 2. Resolved: 1.\n\nc-1"));
        assert!(all.contains("\n\nc-2  resolved  screen form"), "{all}");
    }

    #[test]
    fn a_wrong_id_lists_the_journeys() {
        let refused = |state: &State| comments(state, "login", false).unwrap_err().to_string();
        assert_eq!(
            refused(&state()),
            "there is no journey login. There are: sign-in (Sign in)"
        );
        assert_eq!(refused(&State::default()), "there are no journeys");
    }
}
