use mh_i18n::Lang;
use mh_protocol::agents::Agent;
use mh_protocol::push::{BotSender, Sender, Target};
use mh_protocol::settings::{self, AgentProfile, Avatar};
use serde_json::{Value, json};

use crate::texts;
use crate::watch::{Notice, open_gate};

const LONGEST: usize = 240;

fn needs_you_title(name: &str, fallback: &str, lang: Lang) -> String {
    let who = name.trim();
    let label = if who.is_empty() { fallback } else { who };
    format!("{label} {}", texts::NEEDS_YOU.get(lang))
}

fn agent_profile_avatar(agent: &Agent, profiles: &[AgentProfile]) -> Option<Avatar> {
    if agent.avatar.expression.is_some()
        && let Some(fold) = agent.avatar.fold_avatar()
    {
        return Some(fold);
    }
    if let Some(found) = agent
        .profile_id
        .as_deref()
        .and_then(|id| profiles.iter().find(|p| p.id == id))
        && (!found.avatar.shape.trim().is_empty() || !found.avatar.color.trim().is_empty())
    {
        return Some(found.avatar.clone());
    }
    if let Some(fold) = agent.avatar.fold_avatar() {
        return Some(fold);
    }
    let found = profiles
        .iter()
        .find(|p| p.name.eq_ignore_ascii_case(&agent.name))?;
    if found.avatar.shape.trim().is_empty() && found.avatar.color.trim().is_empty() {
        return None;
    }
    Some(found.avatar.clone())
}

fn bot_sender(bot: &Agent, group: Option<(&str, &str)>) -> Sender {
    let avatar = bot.bot_avatar();
    Sender::Bot {
        bot: BotSender {
            id: Some(bot.id.clone()),
            name: Some(bot.name.clone()),
            shape: avatar.shape,
            color: avatar.color,
            expression: avatar.expression,
            group: group.map(|(id, _)| id.to_owned()),
            group_name: group
                .map(|(_, name)| name.trim())
                .filter(|name| !name.is_empty())
                .map(ToOwned::to_owned),
        },
    }
}

pub fn payload(notice: &Notice, settings: &settings::State, lang: Lang) -> Value {
    let (title, subtitle, body, thread, open, sender) = match notice {
        Notice::Gate(agent) => {
            let gate = open_gate(agent);
            let gate_body = gate.map_or("", |gate| gate.title.trim());
            let body = if gate_body.is_empty() {
                plain(&format!(
                    "{} · {}",
                    agent.folder,
                    texts::NEEDS_APPROVAL.get(lang)
                ))
            } else {
                plain(gate_body)
            };
            (
                needs_you_title(&agent.name, texts::AGENT_FALLBACK.get(lang), lang),
                String::new(),
                body,
                agent.id.clone(),
                Target::Agent {
                    agent: agent.id.clone(),
                    gate: gate.map(|gate| gate.id.clone()),
                },
                Sender::Agent {
                    agent: agent.avatar.shape.clone(),
                    avatar: agent_profile_avatar(agent, &settings.agents),
                },
            )
        }
        Notice::Reply(message) => (
            needs_you_title(&settings.chief.name, "Chief", lang),
            String::new(),
            match &message.error {
                Some(error) => plain(&format!("{}: {error}", texts::FAILED.get(lang))),
                None => plain(&message.text),
            },
            "chat".to_owned(),
            Target::Chat {
                message: Some(message.id.clone()),
            },
            Sender::Chief {
                chief: settings.chief.avatar.clone(),
            },
        ),
        Notice::BotReply { bot, message } => (
            needs_you_title(&bot.name, "Bot", lang),
            String::new(),
            match &message.error {
                Some(error) => plain(&format!("{}: {error}", texts::FAILED.get(lang))),
                None => plain(&message.text),
            },
            format!("bot:{}", bot.id),
            Target::Bot {
                bot: bot.id.clone(),
                message: Some(message.id.clone()),
            },
            bot_sender(bot, None),
        ),
        Notice::GroupReply {
            group,
            bot,
            message,
        } => {
            let raw = match &message.error {
                Some(error) => format!("{}: {error}", texts::FAILED.get(lang)),
                None => message.text.clone(),
            };
            let body = if group.name.trim().is_empty() {
                plain(&raw)
            } else {
                plain(&format!("{} · {raw}", group.name.trim()))
            };
            (
                needs_you_title(&bot.name, "Bot", lang),
                String::new(),
                body,
                format!("bot-group:{}", group.id),
                Target::BotGroup {
                    bot_group: group.id.clone(),
                    bot: Some(bot.id.clone()),
                    message: Some(message.id.clone()),
                },
                bot_sender(bot, Some((&group.id, &group.name))),
            )
        }
    };
    json!({
        "aps": {
            "alert": { "title": title, "subtitle": subtitle, "body": body },
            "sound": "default",
            "mutable-content": 1,
            "thread-id": thread,
        },
        "open": open,
        "sender": sender,
    })
}

fn plain(text: &str) -> String {
    let words: Vec<&str> = text.split_whitespace().collect();
    let line = words.join(" ").replace(['*', '`'], "");
    if line.chars().count() <= LONGEST {
        return line;
    }
    let cut: String = line.chars().take(LONGEST).collect();
    format!("{}…", cut.trim_end())
}

#[cfg(test)]
mod tests {
    use mh_protocol::agents::{
        AgentAvatar, AgentMessage, AgentMessageSender, BotConfig, Group, GroupMessage, GroupSender,
        Status,
    };
    use mh_protocol::chat::Role;

    use super::*;

    fn sample_bot(id: &str, name: &str, shape: &str, color: &str, expression: &str) -> Agent {
        Agent {
            id: id.into(),
            name: name.into(),
            folder: "ops".into(),
            provider: "anthropic".into(),
            model: None,
            effort: None,
            task: "Ops".into(),
            status: Status::Done,
            started_at: 1,
            finished_at: Some(2),
            progress: None,
            output: String::new(),
            answer: String::new(),
            approved: false,
            parent: None,
            avatar: AgentAvatar {
                shape: shape.into(),
                color: color.into(),
                expression: None,
            },
            inspector: None,
            profile_id: None,
            group: None,
            activity: None,
            plan: Vec::new(),
            archived: false,
            recovered: false,
            messages: Vec::new(),
            total_messages: 0,
            has_more_messages: false,
            tool_count: 0,
            thinking_count: 0,
            activity_rev: 0,
            bot: Some(BotConfig {
                role: "Operations".into(),
                expression: expression.into(),
                notifications: true,
                ..BotConfig::default()
            }),
        }
    }

    #[test]
    fn a_gate_opens_its_agent_and_a_reply_the_chat_with_needs_you_titles() {
        let state = mh_fixtures::demo();
        let agents = state.agents.agents.iter();
        let nori = agents.clone().find(|a| open_gate(a).is_some()).unwrap();
        let notice = Notice::Gate(Box::new(nori.clone()));
        let gate = payload(&notice, &state.settings, Lang::En);
        assert_eq!(
            gate["aps"]["alert"]["title"],
            format!("{} needs you", nori.name)
        );
        assert_eq!(gate["aps"]["alert"]["subtitle"], "");
        assert_eq!(gate["open"]["agent"], nori.id);
        assert_eq!(gate["open"]["gate"], open_gate(nori).unwrap().id);
        assert_eq!(gate["sender"]["agent"], nori.avatar.shape);

        let replies = state.chat.messages.iter();
        let said = replies.clone().find(|m| m.role == Role::Chief).unwrap();
        let reply = payload(&Notice::Reply(said.clone()), &state.settings, Lang::En);
        assert_eq!(
            reply["aps"]["alert"]["title"],
            format!("{} needs you", state.settings.chief.name)
        );
        assert_eq!(reply["aps"]["alert"]["subtitle"], "");
        assert_eq!(reply["open"]["message"], said.id);
        assert_eq!(
            reply["sender"]["chief"]["shape"],
            state.settings.chief.avatar.shape
        );
    }

    #[test]
    fn bot_direct_and_group_payloads_carry_full_avatar_and_targets() {
        let state = mh_fixtures::demo();
        let ops = sample_bot("bot-ops", "Ops", "star", "#f29191", "worried");
        let direct = payload(
            &Notice::BotReply {
                bot: Box::new(ops.clone()),
                message: AgentMessage {
                    id: "am-1".into(),
                    sender: AgentMessageSender::Agent,
                    text: "Pay Olmo Paper $4,820?".into(),
                    at: 1,
                    attachments: Vec::new(),
                    error: None,
                    scheduled_run: None,
                    agent_completion: None,
                    reply_to: None,
                },
            },
            &state.settings,
            Lang::En,
        );
        assert_eq!(direct["aps"]["alert"]["title"], "Ops needs you");
        assert_eq!(direct["aps"]["alert"]["subtitle"], "");
        assert_eq!(direct["aps"]["alert"]["body"], "Pay Olmo Paper $4,820?");
        assert_eq!(direct["aps"]["thread-id"], "bot:bot-ops");
        assert_eq!(
            direct["open"],
            json!({ "bot": "bot-ops", "message": "am-1" })
        );
        assert_eq!(
            direct["sender"],
            json!({
                "bot": {
                    "id": "bot-ops",
                    "name": "Ops",
                    "shape": "star",
                    "color": "#f29191",
                    "expression": "worried",
                }
            })
        );

        let luna = sample_bot("bot-luna", "Luna", "flower", "#b494f0", "happy");
        let group = Group {
            id: "grp-growth".into(),
            name: "Growth".into(),
            members: vec!["bot-luna".into()],
            chief: Some("bot-luna".into()),
            rules: String::new(),
            project: None,
            is_bot_group: true,
            notifications: true,
            pinned: false,
            created_at: 1,
            updated_at: 1,
            messages: Vec::new(),
            total_messages: 0,
            has_more_messages: false,
        };
        let grouped = payload(
            &Notice::GroupReply {
                group: Box::new(group),
                bot: Box::new(luna.clone()),
                message: GroupMessage {
                    id: "gm-1".into(),
                    sender: GroupSender::Agent {
                        id: luna.id.clone(),
                        name: luna.name.clone(),
                        folder: luna.folder.clone(),
                        avatar: luna.avatar.clone(),
                    },
                    text: "Brief PDF listo para revisar".into(),
                    at: 1,
                    attachments: Vec::new(),
                    error: None,
                    scheduled_run: None,
                    reply_to: None,
                },
            },
            &state.settings,
            Lang::Es,
        );
        assert_eq!(grouped["aps"]["alert"]["title"], "Luna te necesita");
        assert_eq!(
            grouped["aps"]["alert"]["body"],
            "Growth · Brief PDF listo para revisar"
        );
        assert_eq!(grouped["aps"]["thread-id"], "bot-group:grp-growth");
        assert_eq!(
            grouped["open"],
            json!({
                "bot_group": "grp-growth",
                "bot": "bot-luna",
                "message": "gm-1",
            })
        );
        assert_eq!(
            grouped["sender"],
            json!({
                "bot": {
                    "id": "bot-luna",
                    "name": "Luna",
                    "shape": "flower",
                    "color": "#b494f0",
                    "expression": "happy",
                    "group": "grp-growth",
                    "group_name": "Growth",
                }
            })
        );
    }

    #[test]
    fn a_notification_speaks_the_language_of_the_owner() {
        let state = mh_fixtures::demo();
        let agents = state.agents.agents.iter();
        let nori = agents.clone().find(|a| open_gate(a).is_some()).unwrap();
        let mut failed = state.chat.messages[0].clone();
        failed.error = Some("quota".into());
        let told = |lang| {
            let alert = |notice| payload(&notice, &state.settings, lang)["aps"]["alert"].clone();
            let gate = alert(Notice::Gate(Box::new(nori.clone())));
            let reply = alert(Notice::Reply(failed.clone()));
            [
                gate["title"].clone(),
                reply["title"].clone(),
                reply["body"].clone(),
            ]
        };
        let english = [
            format!("{} needs you", nori.name),
            format!("{} needs you", state.settings.chief.name),
            "Could not reply: quota".into(),
        ];
        let spanish = [
            format!("{} te necesita", nori.name),
            format!("{} te necesita", state.settings.chief.name),
            "No pudo responder: quota".into(),
        ];
        assert_eq!(told(Lang::En), english);
        assert_eq!(told(Lang::Es), spanish);
    }

    #[test]
    fn long_text_is_cut_on_a_character_and_loses_its_marks() {
        assert_eq!(
            plain("**Listo**,\n\n`kinal-web`  va"),
            "Listo, kinal-web va"
        );
        let long = plain(&"ñ".repeat(4_000));
        assert_eq!(long.chars().count(), LONGEST + 1);
        assert!(long.ends_with('…'));
    }

    #[test]
    fn gate_push_carries_task_specific_fold_avatar_with_expression() {
        let mut state = mh_fixtures::demo();
        state.settings.agents.push(AgentProfile {
            id: "lyddia".into(),
            name: "Audit RLS".into(),
            avatar: Avatar {
                expression: "happy".into(),
                shape: "heart".into(),
                color: "#f094d0".into(),
            },
            provider: "anthropic".into(),
            model: String::new(),
            effort: String::new(),
            instructions: String::new(),
            default_project: Some("lyddia".into()),
        });
        let mut agent = state
            .agents
            .agents
            .iter()
            .find(|a| open_gate(a).is_some())
            .unwrap()
            .clone();
        agent.profile_id = None;
        agent.name = "Audit RLS".into();
        agent.avatar = AgentAvatar {
            shape: "shield".into(),
            color: "#a3e0df".into(),
            expression: Some("focused".into()),
        };
        let gate = payload(&Notice::Gate(Box::new(agent)), &state.settings, Lang::En);
        assert_eq!(
            gate["sender"]["avatar"],
            json!({
                "shape": "shield",
                "color": "#a3e0df",
                "expression": "focused",
            })
        );
    }
}
