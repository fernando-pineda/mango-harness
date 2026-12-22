use axum::Router;
use axum::extract::Query;
use axum::http::HeaderMap;
use axum::http::header::{COOKIE, SET_COOKIE};
use axum::response::{Html, IntoResponse};
use axum::routing::get;
use tokio::net::TcpListener;

pub const DRAFT: [u8; 3] = [0xf5, 0x9e, 0x0b];
pub const SIGNED: [u8; 3] = [0x10, 0xb9, 0x81];
pub const PUBLISHED: [u8; 3] = [0x3b, 0x82, 0xf6];
pub const NAME_FIELD: (i32, i32) = (400, 450);

pub async fn open() -> String {
    let app = Router::new()
        .route("/", get(draft))
        .route("/sign", get(sign))
        .route("/publish", get(publish));
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    format!("http://{address}")
}

fn page([r, g, b]: [u8; 3], title: &str, body: &str) -> Html<String> {
    Html(format!(
        "<!doctype html><title>{title}</title>
        <style>
            body {{ margin: 100px; background: rgb({r} {g} {b}); font: 48px sans-serif }}
            input {{ position: fixed; left: 100px; top: 400px; width: 600px; height: 100px; font: inherit }}
        </style>
        <h1>{title}</h1>{body}"
    ))
}

async fn draft() -> Html<String> {
    let form = "<form action=/sign><input name=name aria-label=Name></form>";
    page(DRAFT, "Draft", form)
}

async fn sign(Query(form): Query<Vec<(String, String)>>) -> impl IntoResponse {
    let name = &form[0].1;
    let cookie = format!("name={name}; Max-Age=86400");
    let link = "<a href=/publish>Publish</a>";
    let signed = page(SIGNED, &format!("Signed by {name}"), link);
    ([(SET_COOKIE, cookie)], signed)
}

async fn publish(headers: HeaderMap) -> Html<String> {
    let cookie = headers.get(COOKIE).map(|cookie| cookie.to_str().unwrap());
    let name = cookie.and_then(|cookie| cookie.strip_prefix("name="));
    let title = format!("Published by {}", name.unwrap_or("nobody"));
    page(PUBLISHED, &title, "")
}
