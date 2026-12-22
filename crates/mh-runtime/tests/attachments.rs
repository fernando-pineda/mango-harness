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
