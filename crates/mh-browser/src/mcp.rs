use std::sync::Arc;

use axum::Json;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::browsers::Browsers;
use crate::error::Error;
use crate::tools::{self, Content};

const VERSIONS: [&str; 3] = ["2025-11-25", "2025-06-18", "2025-03-26"];
const INVALID_REQUEST: i32 = -32600;
const UNKNOWN_METHOD: i32 = -32601;
const INVALID_PARAMS: i32 = -32602;
const NOT_A_CALL: &str = "unknown tool, or arguments that do not match its input schema";

#[derive(Deserialize)]
pub struct Request {
    id: Option<Value>,
    method: Option<String>,
    #[serde(default)]
    params: Value,
}

pub async fn answer(browsers: &Arc<Browsers>, agent: &str, request: Request) -> Response {
    let Some(method) = request.method else {
        return StatusCode::ACCEPTED.into_response();
    };
    let Some(id) = request.id else {
        return if method.starts_with("notifications/") {
            StatusCode::ACCEPTED.into_response()
        } else {
            failure(Value::Null, INVALID_REQUEST, "a request needs an id")
        };
    };
    let result = match method.as_str() {
        "initialize" => greeting(&request.params),
        "ping" => json!({}),
        "tools/list" => json!({ "tools": tools::list() }),
        "tools/call" => {
            let arguments = match request.params.get("arguments") {
                None | Some(Value::Null) => json!({}),
                Some(arguments) => arguments.clone(),
            };
            let call = json!({ "name": request.params["name"], "arguments": arguments });
            match serde_json::from_value(call) {
                Ok(call) => outcome(tools::run(browsers, agent, call).await),
                Err(_) => return failure(id, INVALID_PARAMS, NOT_A_CALL),
            }
        }
        _ => return failure(id, UNKNOWN_METHOD, "unknown method"),
    };
    Json(json!({ "jsonrpc": "2.0", "id": id, "result": result })).into_response()
}

fn greeting(params: &Value) -> Value {
    let wanted = params["protocolVersion"].as_str();
    let version = VERSIONS
        .into_iter()
        .find(|version| wanted == Some(version))
        .unwrap_or(VERSIONS[0]);
    json!({
        "protocolVersion": version,
        "capabilities": { "tools": {} },
        "serverInfo": { "name": "browser", "version": env!("CARGO_PKG_VERSION") },
    })
}

fn outcome(result: Result<Vec<Content>, Error>) -> Value {
    match result {
        Ok(content) => {
            let content: Vec<_> = content
                .into_iter()
                .map(|item| match item {
                    Content::Text(text) => json!({ "type": "text", "text": text }),
                    Content::Png(png) => json!({
                        "type": "image", "mimeType": "image/png", "data": STANDARD.encode(png),
                    }),
                })
                .collect();
            json!({ "content": content })
        }
        Err(error) => json!({
            "content": [{ "type": "text", "text": error.to_string() }],
            "isError": true,
        }),
    }
}

fn failure(id: Value, code: i32, message: &str) -> Response {
    Json(json!({
        "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message },
    }))
    .into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_session_gets_tools_and_no_prompt_text() {
        let greeting = greeting(&json!({ "protocolVersion": "2025-06-18" }));
        assert_eq!(greeting["protocolVersion"], "2025-06-18");
        assert_eq!(greeting["serverInfo"]["name"], "browser");
        assert_eq!(greeting["capabilities"], json!({ "tools": {} }));
        assert_eq!(greeting.get("instructions"), None);
    }

    #[test]
    fn an_unknown_protocol_version_gets_the_newest_one() {
        for params in [json!({}), json!({ "protocolVersion": "1999-01-01" })] {
            assert_eq!(greeting(&params)["protocolVersion"], VERSIONS[0]);
        }
    }

    #[test]
    fn a_refused_action_is_a_tool_error_that_says_why() {
        let result = outcome(Err(Error::OwnerInControl));
        assert_eq!(result["isError"], true);
        assert_eq!(
            result["content"][0]["text"],
            "the owner has control of this browser, so agent input is refused"
        );
    }
}
