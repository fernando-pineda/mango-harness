mod support;

use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use http_body_util::BodyExt;
use mh_core::Domain;
use mh_protocol::chat::{Attachment, AttachmentKind, Command};
use mh_runtime::Chat;
use support::{PNG, World};
use tower::ServiceExt;

async fn upload(app: &axum::Router, name: &str, mime: &str, bytes: &[u8]) -> (StatusCode, Vec<u8>) {
    let request = Request::builder()
        .method("POST")
        .uri("/v1/chat/attachments")
        .header("x-filename", name)
        .header(header::CONTENT_TYPE, mime)
        .body(Body::from(bytes.to_vec()))
        .unwrap();
    let response = app.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let body = response.into_body().collect().await.unwrap().to_bytes();
    (status, body.to_vec())
}

#[tokio::test]
async fn attachments_upload_download_with_range_and_forward_image_blocks_to_chief() {
    let world = World::new("resume,image").await;
    let routes = Chat(world.runtime.clone()).routes();

    let (status, empty_body) = upload(&routes, "empty.txt", "text/plain", b"").await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(!empty_body.is_empty());

    let (status, body) = upload(&routes, "screen%20shot.png", "image/png", PNG).await;
    assert_eq!(status, StatusCode::CREATED);
    let image: Attachment = serde_json::from_slice(&body).unwrap();
    assert_eq!(image.kind, AttachmentKind::Image);
    assert_eq!(image.name, "screen shot.png");
    assert_eq!(image.mime, "image/png");
    assert_eq!(image.size, PNG.len() as u64);
    assert_eq!(image.path, format!("/v1/chat/attachments/{}", image.id));

    let (status, body) = upload(&routes, "notes.pdf", "application/pdf", b"%PDF-1.7 test").await;
    assert_eq!(status, StatusCode::CREATED);
    let doc: Attachment = serde_json::from_slice(&body).unwrap();
    assert_eq!(doc.kind, AttachmentKind::File);

    let response = routes
        .clone()
        .oneshot(
            Request::builder()
                .uri(&image.path)
                .header(header::RANGE, "bytes=0-7")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::PARTIAL_CONTENT);
    assert_eq!(response.headers()[header::CONTENT_TYPE], "image/png");
    let slice = response.into_body().collect().await.unwrap().to_bytes();
    assert_eq!(slice.as_ref(), &PNG[..8]);

    let missing = routes
        .clone()
        .oneshot(
            Request::builder()
                .uri("/v1/chat/attachments/..%2Fsecret")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(missing.status(), StatusCode::NOT_FOUND);

    world
        .chat(Command::Send {
            text: String::new(),
            reply_to: None,
            attachments: vec![image.clone(), doc.clone()],
        })
        .await;
    let reply = world.idle().await;
    assert!(reply.error.is_none());

    let sent_owner = &world.state().chat.messages[0];
    assert_eq!(sent_owner.attachments, vec![image, doc]);

    let prompt_req = &world.requests("session/prompt")[0];
    let blocks = prompt_req["prompt"].as_array().unwrap();
    assert_eq!(blocks.len(), 2);
    assert_eq!(blocks[0]["type"], "text");
    let text = blocks[0]["text"].as_str().unwrap();
    assert!(text.contains("Attached files:"), "{text}");
    assert!(text.contains("screen shot.png"), "{text}");
    assert!(text.contains("notes.pdf"), "{text}");
    assert_eq!(blocks[1]["type"], "image");
    assert_eq!(blocks[1]["mimeType"], "image/png");
}

#[tokio::test]
async fn unknown_attachment_is_refused_before_posting_to_chat() {
    let world = World::new("resume").await;
    let bogus = Attachment {
        id: "doesnotexist.png".into(),
        kind: AttachmentKind::Image,
        name: "fake.png".into(),
        mime: "image/png".into(),
        size: 10,
        path: "/v1/chat/attachments/doesnotexist.png".into(),
    };
    let error = Chat(world.runtime.clone())
        .handle(Command::Send {
            text: "check this".into(),
            reply_to: None,
            attachments: vec![bogus],
        })
        .await
        .unwrap_err();
    assert!(!error.to_string().is_empty());
    assert!(world.state().chat.messages.is_empty());
}

#[tokio::test]
async fn bot_and_bot_group_receive_attachments_and_voice_messages() {
    use mh_protocol::agents::{BotInput, Command as AgentCommand, Status};
    use mh_runtime::Agents;

    let world = World::new("resume,image,audio").await;
    let routes = Chat(world.runtime.clone()).routes();

    let (status, body) = upload(&routes, "chart.png", "image/png", PNG).await;
    assert_eq!(status, StatusCode::CREATED);
    let image: Attachment = serde_json::from_slice(&body).unwrap();

    let (status, body) = upload(&routes, "brief.pdf", "application/pdf", b"%PDF-1.7 hi").await;
    assert_eq!(status, StatusCode::CREATED);
    let pdf: Attachment = serde_json::from_slice(&body).unwrap();

    world
        .agents(AgentCommand::UpsertBot(Box::new(BotInput {
            id: Some("bot-sol".into()),
            name: "Sol".into(),
            role: "Analyst".into(),
            folder: "shield".into(),
            provider: "anthropic".into(),
            model: None,
            effort: None,
            shape: "flower".into(),
            color: "#b494f0".into(),
            expression: "neutral".into(),
            soul: String::new(),
            instructions: String::new(),
            notifications: true,
            paused: Some(false),
            ..Default::default()
        })))
        .await
        .unwrap();

    // Unknown attachment refused on direct bot
    let bogus = Attachment {
        id: "missing.png".into(),
        kind: AttachmentKind::Image,
        name: "missing.png".into(),
        mime: "image/png".into(),
        size: 10,
        path: "/v1/chat/attachments/missing.png".into(),
    };
    assert!(
        world
            .agents(AgentCommand::SendMessage {
                agent: "bot-sol".into(),
                text: String::new(),
                attachments: vec![bogus.clone()],
                reply_to: None,
            })
            .await
            .is_err()
    );

    // Direct bot receives image + PDF attachment list and inline image block
    world
        .agents(AgentCommand::SendMessage {
            agent: "bot-sol".into(),
            text: String::new(),
            attachments: vec![image.clone(), pdf.clone()],
            reply_to: None,
        })
        .await
        .unwrap();
    world
        .until("bot-sol-att", |s| {
            let bot = s.agents.agents.iter().find(|a| a.id == "bot-sol")?;
            (bot.status == Status::Done && bot.messages.len() >= 2).then_some(())
        })
        .await;
    let bot = world
        .state()
        .agents
        .agents
        .into_iter()
        .find(|a| a.id == "bot-sol")
        .unwrap();
    assert_eq!(
        bot.messages[0].attachments,
        vec![image.clone(), pdf.clone()]
    );
    let prompts = world.requests("session/prompt");
    let first_blocks = prompts[0]["prompt"].as_array().unwrap();
    let first_text = first_blocks[0]["text"].as_str().unwrap();
    assert!(first_text.contains("Attached files:"), "{first_text}");
    assert!(first_text.contains("chart.png"), "{first_text}");
    assert!(first_text.contains("brief.pdf"), "{first_text}");
    assert!(
        first_blocks.iter().any(|b| b["type"] == "image"),
        "expected inline image block in bot prompt: {first_blocks:?}"
    );

    // Direct bot voice note transcribes and delivers to bot
    world
        .agents(AgentCommand::RequestChangesAudio {
            agent: "bot-sol".into(),
            gate: None,
            mime: "audio/wav".into(),
            data_b64: "UklGRg==".into(),
            reply_to: None,
        })
        .await
        .unwrap();
    world
        .until("bot-sol-voice", |s| {
            let bot = s.agents.agents.iter().find(|a| a.id == "bot-sol")?;
            (bot.status == Status::Done && bot.messages.len() >= 4).then_some(())
        })
        .await;
    let bot = world
        .state()
        .agents
        .agents
        .into_iter()
        .find(|a| a.id == "bot-sol")
        .unwrap();
    assert!(
        bot.messages
            .iter()
            .any(|m| m.text.contains("arregla el onboarding")),
        "expected transcribed voice note in bot messages: {:?}",
        bot.messages
    );

    // Create a Bot Group with Sol and test attachments + SendGroupAudio
    world
        .agents(AgentCommand::UpsertGroup {
            id: Some("bg-growth".into()),
            name: "Growth".into(),
            members: vec!["bot-sol".into()],
            chief: Some("bot-sol".into()),
            rules: None,
            project: Some("shield".into()),
            is_bot_group: true,
            notifications: Some(true),
        })
        .await
        .unwrap();

    // Unknown attachment refused on bot group
    assert!(
        Agents(world.runtime.clone())
            .handle(AgentCommand::SendGroupMessage {
                group: "bg-growth".into(),
                text: String::new(),
                attachments: vec![bogus],
                reply_to: None,
            })
            .await
            .is_err()
    );

    world
        .agents(AgentCommand::SendGroupMessage {
            group: "bg-growth".into(),
            text: "@Sol check files".into(),
            attachments: vec![image.clone(), pdf.clone()],
            reply_to: None,
        })
        .await
        .unwrap();
    world
        .until("bg-att", |s| {
            let grp = s.agents.groups.iter().find(|g| g.id == "bg-growth")?;
            (grp.messages.len() >= 2).then_some(())
        })
        .await;
    let grp = world
        .state()
        .agents
        .groups
        .into_iter()
        .find(|g| g.id == "bg-growth")
        .unwrap();
    assert_eq!(grp.messages[0].attachments, vec![image, pdf]);

    world
        .agents(AgentCommand::SendGroupAudio {
            group: "bg-growth".into(),
            mime: "audio/wav".into(),
            data_b64: "UklGRg==".into(),
            reply_to: None,
        })
        .await
        .unwrap();
    world
        .until("bg-voice", |s| {
            let grp = s.agents.groups.iter().find(|g| g.id == "bg-growth")?;
            (grp.messages.len() >= 4).then_some(())
        })
        .await;
    let grp = world
        .state()
        .agents
        .groups
        .into_iter()
        .find(|g| g.id == "bg-growth")
        .unwrap();
    assert!(
        grp.messages
            .iter()
            .any(|m| m.text.contains("arregla el onboarding")),
        "expected transcribed voice note in bot group messages: {:?}",
        grp.messages
    );

    // Paused bot refuses RequestChangesAudio immediately
    world
        .agents(AgentCommand::SetBotPaused {
            id: "bot-sol".into(),
            paused: true,
        })
        .await
        .unwrap();
    assert!(
        world
            .agents(AgentCommand::RequestChangesAudio {
                agent: "bot-sol".into(),
                gate: None,
                mime: "audio/wav".into(),
                data_b64: "UklGRg==".into(),
                reply_to: None,
            })
            .await
            .is_err()
    );
}
