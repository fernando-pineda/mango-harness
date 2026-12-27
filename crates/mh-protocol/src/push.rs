use serde::{Deserialize, Serialize};

use crate::settings::Avatar;
use crate::{AgentId, GroupId, MessageId};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Environment {
    Sandbox,
    Production,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", content = "data", rename_all = "snake_case")]
pub enum Command {
    Register {
        device: String,
        token: String,
        environment: Environment,
    },
    Unregister {
        device: String,
    },
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct BotSender {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<AgentId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    pub shape: String,
    pub color: String,
    pub expression: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<GroupId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group_name: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Sender {
    Chief {
        chief: Avatar,
    },
    Bot {
        bot: BotSender,
    },
    Agent {
        agent: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        avatar: Option<Avatar>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Target {
    BotGroup {
        bot_group: GroupId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        bot: Option<AgentId>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        message: Option<MessageId>,
    },
    Group {
        group: GroupId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        message: Option<MessageId>,
    },
    Bot {
        bot: AgentId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        message: Option<MessageId>,
    },
    Agent {
        agent: AgentId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        gate: Option<String>,
    },
    Chat {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        message: Option<MessageId>,
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sender_variants_preserve_legacy_and_bot_wire_shapes() {
        let chief = Sender::Chief {
            chief: Avatar {
                expression: "feliz".into(),
                shape: "bean".into(),
                color: "durazno".into(),
            },
        };
        let chief_json = serde_json::to_value(&chief).unwrap();
        assert_eq!(
            chief_json,
            serde_json::json!({
                "chief": { "expression": "feliz", "shape": "bean", "color": "durazno" }
            })
        );
        assert_eq!(serde_json::from_value::<Sender>(chief_json).unwrap(), chief);

        let agent = Sender::Agent {
            agent: "nori".into(),
            avatar: None,
        };
        let agent_json = serde_json::to_value(&agent).unwrap();
        assert_eq!(agent_json, serde_json::json!({ "agent": "nori" }));
        assert_eq!(serde_json::from_value::<Sender>(agent_json).unwrap(), agent);

        let bot = Sender::Bot {
            bot: BotSender {
                id: Some("bot-ops".into()),
                name: Some("Ops".into()),
                shape: "star".into(),
                color: "#f29191".into(),
                expression: "neutral".into(),
                group: Some("grp-growth".into()),
                group_name: Some("Growth".into()),
            },
        };
        let bot_json = serde_json::to_value(&bot).unwrap();
        assert_eq!(
            bot_json,
            serde_json::json!({
                "bot": {
                    "id": "bot-ops",
                    "name": "Ops",
                    "shape": "star",
                    "color": "#f29191",
                    "expression": "neutral",
                    "group": "grp-growth",
                    "group_name": "Growth",
                }
            })
        );
        assert_eq!(serde_json::from_value::<Sender>(bot_json).unwrap(), bot);
    }

    #[test]
    fn target_variants_roundtrip_without_ambiguity() {
        let targets = [
            Target::BotGroup {
                bot_group: "grp-growth".into(),
                bot: Some("bot-luna".into()),
                message: Some("gm-1".into()),
            },
            Target::Group {
                group: "release".into(),
                message: Some("gm-2".into()),
            },
            Target::Bot {
                bot: "bot-ops".into(),
                message: Some("am-1".into()),
            },
            Target::Agent {
                agent: "nori".into(),
                gate: Some("g-1".into()),
            },
            Target::Chat {
                message: Some("m-1".into()),
            },
        ];
        for target in targets {
            let encoded = serde_json::to_value(&target).unwrap();
            let decoded: Target = serde_json::from_value(encoded).unwrap();
            assert_eq!(decoded, target);
        }
    }
}
