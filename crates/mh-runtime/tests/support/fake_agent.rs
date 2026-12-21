use std::io::{Lines, StdinLock, Write};
use std::path::PathBuf;
use std::process::Command;

use serde_json::{Value, json};

struct Fake {
    home: PathBuf,
    caps: String,
    input: Lines<StdinLock<'static>>,
    model: String,
    next: u64,
}

fn send(message: &Value) {
    let mut out = std::io::stdout().lock();
    writeln!(out, "{message}").expect("the client reads");
    out.flush().expect("the client reads");
}

fn update(session: &str, update: Value) {
    send(&json!({
        "jsonrpc": "2.0",
        "method": "session/update",
        "params": { "sessionId": session, "update": update },
    }));
}

fn say(session: &str, text: &str) {
    update(
        session,
        json!({
            "sessionUpdate": "agent_message_chunk",
            "messageId": "m1",
            "content": { "type": "text", "text": text },
        }),
    );
}

impl Fake {
    fn has(&self, cap: &str) -> bool {
        self.caps.split(',').any(|own| own == cap)
    }

    fn log(&self, message: &Value) {
        let mut log = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(self.home.join("requests.jsonl"))
            .expect("the log opens");
        log.write_all(format!("{message}\n").as_bytes())
            .expect("the log writes");
    }

    fn read(&mut self) -> Option<Value> {
        let line = self.input.next()?.ok()?;
        let message: Value = serde_json::from_str(&line).expect("the client sends JSON");
        self.log(&message);
        Some(message)
    }

    fn capabilities(&self) -> Value {
        let mut session = json!({ "delete": {} });
        if self.has("resume") {
            session["resume"] = json!({});
        }
        if self.has("system") {
            session["systemPrompt"] = json!({});
        }
        let mut all = json!({
            "loadSession": self.has("load"),
            "mcpCapabilities": { "http": true },
            "promptCapabilities": { "audio": self.has("audio") },
            "sessionCapabilities": session,
        });
        if self.has("quota") {
            all["quota"] = json!({});
        }
        all
    }

    fn options(&self) -> Value {
        json!([{
            "id": "model",
            "category": "model",
            "currentValue": self.model,
            "options": [{ "value": "fake-large" }, { "value": "fake-small" }],
        }])
    }

    fn hold(&self) {
        while self.has("hold") && !self.home.join("open").exists() {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    fn session_file(&self, id: &str) -> PathBuf {
        self.home.join(format!("session-{id}"))
    }

    fn answer(&mut self, method: &str, params: &Value) -> Result<Value, Value> {
        match method {
            "initialize" => {
                Ok(json!({ "protocolVersion": 1, "agentCapabilities": self.capabilities() }))
            }
            "session/new" => {
                self.hold();
                let id = format!("{}-{}", std::process::id(), self.next);
                self.next += 1;
                std::fs::write(self.session_file(&id), "").expect("the session saves");
                Ok(json!({ "sessionId": id, "configOptions": self.options() }))
            }
            "session/load" | "session/resume" => {
                self.hold();
                let id = params["sessionId"].as_str().unwrap_or_default();
                if !self.session_file(id).is_file() {
                    return Err(json!({ "code": -32002, "message": "Session not found" }));
                }
                if method == "session/load" {
                    say(id, "replayed history");
                }
                Ok(json!({ "configOptions": self.options() }))
            }
            "session/set_config_option" => {
                self.model = params["value"].as_str().unwrap_or_default().to_owned();
                Ok(json!({ "configOptions": self.options() }))
            }
            "session/delete" => Ok(json!({})),
            "session/prompt" => self.prompt(params),
            "quota/status" => Ok(json!({ "pools": [{ "poolId": "plan", "meters": [
                { "meterId": "five_hour", "usedPercent": 42.0, "window": "PT5H",
                  "resetsAt": "2026-12-22T00:00:00Z" },
            ]}]})),
            _ => Err(json!({ "code": -32601, "message": "Method not found" })),
        }
    }

    fn prompt(&mut self, params: &Value) -> Result<Value, Value> {
        let session = params["sessionId"].as_str().unwrap_or_default().to_owned();
        let blocks = params["prompt"].as_array().cloned().unwrap_or_default();
        if blocks.iter().any(|block| block["type"] == "audio") {
            say(&session, " arregla el onboarding ");
            return Ok(json!({ "stopReason": "end_turn" }));
        }
        let text = blocks[0]["text"].as_str().unwrap_or_default().to_owned();
        if text.contains("Answer with JSON only") {
            let review = std::fs::read_to_string(self.home.join("review"));
            say(&session, &review.expect("the test writes a review"));
            return Ok(json!({ "stopReason": "end_turn" }));
        }
        let script = std::fs::read_to_string(self.home.join("script")).unwrap_or_default();
        let mut spoke = false;
        for line in script.lines().chain(text.lines()) {
            let Some((verb, rest)) = line
                .strip_prefix('!')
                .map(|line| line.split_once(' ').unwrap_or((line, "")))
            else {
                continue;
            };
            match verb {
                "say" => {
                    say(&session, &rest.replace("\\n", "\n"));
                    spoke = true;
                }
                "usage" => {
                    let numbers: Vec<u64> =
                        rest.split(' ').filter_map(|n| n.parse().ok()).collect();
                    update(
                        &session,
                        json!({
                            "sessionUpdate": "usage_update", "used": numbers[0], "size": numbers[1],
                        }),
                    );
                }
                "compacted" => update(
                    &session,
                    json!({
                        "sessionUpdate": "compaction_update", "compactionId": "c", "status": "completed",
                    }),
                ),
                "plan" => {
                    let numbers: Vec<usize> =
                        rest.split(' ').filter_map(|n| n.parse().ok()).collect();
                    let entries: Vec<_> = (0..numbers[1])
                        .map(|n| {
                            json!({
                                "content": format!("step {n}"),
                                "priority": "medium",
                                "status": if n < numbers[0] { "completed" } else { "pending" },
                            })
                        })
                        .collect();
                    update(
                        &session,
                        json!({ "sessionUpdate": "plan", "entries": entries }),
                    );
                }
                "subagent" => {
                    for state in [
                        json!({ "state": "running" }),
                        json!({ "state": "idle", "stopReason": "end_turn" }),
                    ] {
                        update(
                            &session,
                            json!({
                                "sessionUpdate": "subagent_update",
                                "sessionId": format!("child-{rest}"),
                                "title": rest,
                                "state": state,
                            }),
                        );
                    }
                }
                "run" => {
                    update(
                        &session,
                        json!({
                            "sessionUpdate": "tool_call", "toolCallId": "t", "name": "Bash",
                            "kind": "execute", "status": "pending",
                        }),
                    );
                    let done = Command::new("sh")
                        .args(["-c", rest])
                        .output()
                        .expect("sh runs");
                    let status = if done.status.success() {
                        "completed"
                    } else {
                        "failed"
                    };
                    let output = String::from_utf8_lossy(&done.stderr).into_owned();
                    update(
                        &session,
                        json!({
                            "sessionUpdate": "tool_call_update", "toolCallId": "t", "name": "Bash",
                            "status": status,
                            "content": [{ "type": "content", "content": { "type": "text", "text": output } }],
                        }),
                    );
                }
                "wait" => {
                    say(&session, "working");
                    while let Some(message) = self.read() {
                        if message["method"] == "session/cancel" {
                            return Ok(json!({ "stopReason": "cancelled" }));
                        }
                    }
                    std::process::exit(0);
                }
                "stubborn" => {
                    say(&session, "working");
                    while self
                        .read()
                        .is_some_and(|message| message["method"] != "session/cancel")
                    {
                    }
                    update(
                        &session,
                        json!({ "sessionUpdate": "tool_call", "toolCallId": "t", "kind": "execute" }),
                    );
                    let entries = json!([
                        { "content": "a", "status": "completed" },
                        { "content": "b", "status": "in_progress" },
                    ]);
                    update(
                        &session,
                        json!({ "sessionUpdate": "plan", "entries": entries }),
                    );
                    return Ok(json!({ "stopReason": "cancelled" }));
                }
                "child" => update(
                    &session,
                    json!({
                        "sessionUpdate": "subagent_update",
                        "sessionId": format!("child-{rest}"),
                        "title": rest,
                        "state": { "state": "running" },
                    }),
                ),
                "crash" => std::process::exit(3),
                "refuse" => return Err(json!({ "code": -32603, "message": rest })),
                _ => {}
            }
        }
        if !spoke {
            say(&session, &format!("got: {text}"));
        }
        Ok(json!({ "stopReason": "end_turn" }))
    }

    fn serve(&mut self) {
        while let Some(message) = self.read() {
            let Some(id) = message.get("id").cloned() else {
                continue;
            };
            let method = message["method"].as_str().unwrap_or_default().to_owned();
            let reply = match self.answer(&method, &message["params"]) {
                Ok(result) => json!({ "jsonrpc": "2.0", "id": id, "result": result }),
                Err(error) => json!({ "jsonrpc": "2.0", "id": id, "error": error }),
            };
            send(&reply);
        }
    }
}

fn main() {
    let mut args = std::env::args().skip(1);
    let home = PathBuf::from(args.next().expect("usage: mh-fake-agent HOME CAPS"));
    let caps = args.next().unwrap_or_default();
    Fake {
        home,
        caps,
        input: std::io::stdin().lines(),
        model: "fake-large".to_owned(),
        next: 0,
    }
    .serve();
}
