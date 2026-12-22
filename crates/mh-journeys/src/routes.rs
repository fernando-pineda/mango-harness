use std::io::ErrorKind;
use std::sync::Arc;

use axum::extract::multipart::{Field, MultipartRejection};
use axum::extract::{DefaultBodyLimit, Multipart, Path, State};
use axum::http::{StatusCode, header};
use axum::response::IntoResponse;
use axum::routing::{get, put};
use axum::{Extension, Json, Router};
use mh_core::Sender;
use mh_protocol::journeys::Journey;
use tokio::task::spawn_blocking;

use crate::captures::{self, Delivery};
use crate::error::{Error, Result};
use crate::manifest::Manifest;
use crate::service::Desk;

pub const MAX_UPLOAD_MB: usize = 256;
const MAX_CAPTURE_MB: usize = 12;
const MAX_MANIFEST_MB: usize = 1;
const MANIFEST: &str = "journey";
const NEVER_CHANGES: &str = "private, max-age=31536000, immutable";

pub fn router(desk: Arc<Desk>) -> Router {
    Router::new()
        .route("/v1/journeys/{id}", put(publish))
        .route("/v1/journeys/{id}/{file}", get(capture))
        .layer(DefaultBodyLimit::max(MAX_UPLOAD_MB << 20))
        .with_state(desk)
}

async fn capture(
    State(desk): State<Arc<Desk>>,
    Path((id, file)): Path<(String, String)>,
) -> Result<impl IntoResponse> {
    let path = desk.shelf.find(&id, &file).ok_or(Error::NoCapture)?;
    let headers = [
        (header::CONTENT_TYPE, "image/png"),
        (header::CACHE_CONTROL, NEVER_CHANGES),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
    ];
    match tokio::fs::read(path).await {
        Ok(bytes) => Ok((headers, bytes)),
        Err(error) if error.kind() == ErrorKind::NotFound => Err(Error::NoCapture),
        Err(error) => Err(error.into()),
    }
}

async fn publish(
    State(desk): State<Arc<Desk>>,
    Extension(sender): Extension<Sender>,
    Path(id): Path<String>,
    upload: Result<Multipart, MultipartRejection>,
) -> Result<(StatusCode, Json<Journey>)> {
    let mut upload = upload?;
    let received = receive(&desk, &id, &mut upload).await;
    if received.is_err() {
        while let Ok(Some(_)) = upload.next_field().await {}
    }
    let (manifest, delivery) = received?;
    let (journey, created) = spawn_blocking(move || desk.publish(sender, &id, manifest, delivery))
        .await
        .expect("publishing does not panic")?;
    let status = if created {
        StatusCode::CREATED
    } else {
        StatusCode::OK
    };
    Ok((status, Json(journey)))
}

async fn receive(desk: &Desk, id: &str, upload: &mut Multipart) -> Result<(Manifest, Delivery)> {
    if !captures::is_id(id) {
        return Err(Error::BadId);
    }
    let mut manifest = None;
    let mut delivery = desk.shelf.open_delivery()?;
    while let Some(field) = upload.next_field().await? {
        let label = field.name().unwrap_or_default().to_string();
        if label == MANIFEST {
            let json = read(field, &label, MAX_MANIFEST_MB).await?;
            if manifest.replace(Manifest::parse(&json)?).is_some() {
                return Err(Error::RepeatedPart(label));
            }
        } else {
            let bytes = read(field, &label, MAX_CAPTURE_MB).await?;
            delivery = spawn_blocking(move || delivery.add(label, &bytes).map(|()| delivery))
                .await
                .expect("storing a capture does not panic")?;
        }
    }
    Ok((manifest.ok_or(Error::NoManifest)?, delivery))
}

async fn read(mut field: Field<'_>, label: &str, max_mb: usize) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    while let Some(chunk) = field.chunk().await? {
        if bytes.len() + chunk.len() > max_mb << 20 {
            return Err(Error::LargePart(label.into(), max_mb));
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}
