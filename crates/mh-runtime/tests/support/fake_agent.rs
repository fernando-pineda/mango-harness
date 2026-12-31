use std::io::Write;
use std::path::PathBuf;
use std::process::Command;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::time::Duration;

use serde_json::{Value, json};

#[derive(Clone, Copy, PartialEq)]
enum Cli {
    Claude,
    Antigravity,
    Codex,
    OpenCode,
    ZCode,
}

struct CatalogModel {
    id: String,
    name: Option<String>,
    efforts: Vec<String>,
    current_effort: Option<String>,
}

struct Catalog {
    effort_config_id: String,
    models: Vec<CatalogModel>,
    omit_config_on_switch: bool,
    refuse_switch_code: Option<i64>,
    switch_delay_ms: u64,
    listed_only: bool,
}

impl Catalog {
    fn load(home: &std::path::Path) -> Option<(Self, String, Option<String>)> {
        let raw = std::fs::read_to_string(home.join("model-catalog.json")).ok()?;
        let data: Value = serde_json::from_str(&raw).expect("model-catalog.json is valid JSON");
        let models: Vec<CatalogModel> = data["models"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|item| {
                let id = item["id"].as_str()?.to_owned();
                let name = item["name"].as_str().map(str::to_owned);
                let efforts = item["efforts"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|v| v.as_str().map(str::to_owned))
                    .collect();
                let current_effort = item["currentEffort"].as_str().map(str::to_owned);
                Some(CatalogModel {
                    id,
                    name,
                    efforts,
                    current_effort,
                })
            })
            .collect();
        let default_model = data["defaultModel"]
            .as_str()
            .map(str::to_owned)
            .or_else(|| models.first().map(|m| m.id.clone()))
            .unwrap_or_default();
        let default_effort = models
            .iter()
            .find(|m| m.id == default_model)
            .and_then(|m| m.current_effort.clone());
        let catalog = Self {
            effort_config_id: data["effortConfigId"]
                .as_str()
                .unwrap_or("thought_level")
                .to_owned(),
            models,
            omit_config_on_switch: data["omitConfigOnSwitch"] == true,
            refuse_switch_code: data["refuseSwitchCode"].as_i64(),
            switch_delay_ms: data["switchDelayMs"].as_u64().unwrap_or(0),
            listed_only: data["listedOnly"] == true,
        };
        Some((catalog, default_model, default_effort))
    }

    fn model(&self, id: &str) -> Option<&CatalogModel> {
        self.models.iter().find(|m| m.id == id)
    }

    fn config_options(&self, current_model: &str, current_effort: Option<&str>) -> Value {
        let model_entries: Vec<Value> = self
            .models
            .iter()
            .map(|m| {
                json!({
                    "value": m.id,
                    "name": m.name.as_deref().unwrap_or(&m.id),
                })
            })
            .collect();
        let mut options = vec![json!({
            "id": "model",
            "category": "model",
            "currentValue": current_model,
            "options": model_entries,
        })];
        if let Some(model) = self.model(current_model)
            && !model.efforts.is_empty()
        {
            let value = current_effort
                .or(model.current_effort.as_deref())
                .or_else(|| model.efforts.first().map(String::as_str))
                .unwrap_or("default");
            let effort_entries: Vec<Value> = model
                .efforts
                .iter()
                .map(|level| json!({ "value": level, "name": level }))
                .collect();
            options.push(json!({
                "id": self.effort_config_id,
                "category": "thought_level",
                "currentValue": value,
                "options": effort_entries,
            }));
        }
        Value::Array(options)
    }

    fn available_models(&self, current_model: &str) -> Value {
        let items: Vec<Value> = self
            .models
            .iter()
            .map(|m| {
                json!({
                    "modelId": m.id,
                    "name": m.name.as_deref().unwrap_or(&m.id),
                })
            })
            .collect();
        json!({
            "currentModelId": current_model,
            "availableModels": items,
        })
    }
}

struct Fake {
    cli: Cli,
    flags: Vec<String>,
    home: PathBuf,
    caps: String,
    input: Receiver<String>,
    model: String,
    effort: Option<String>,
    catalog: Option<Catalog>,
    next: u64,
    asked: Value,
    unanswered: Option<Value>,
    message: u64,
    leaving: bool,
}

fn lists(rules: &Value, rule: &Value) -> bool {
    rules.as_array().is_some_and(|rules| rules.contains(rule))
}

fn send(message: &Value) {
    let mut out = std::io::stdout().lock();
    writeln!(out, "{message}").expect("the client reads");
    out.flush().expect("the client reads");
}

fn send_at_once(messages: &[Value]) {
    let lines: String = messages
        .iter()
        .map(|message| format!("{message}\n"))
        .collect();
    let mut out = std::io::stdout().lock();
    out.write_all(lines.as_bytes()).expect("the client reads");
    out.flush().expect("the client reads");
}

fn update(session: &str, update: Value) {
    send(&json!({
        "jsonrpc": "2.0",
        "method": "session/update",
        "params": { "sessionId": session, "update": update },
    }));
}

fn say(session: &str, message: &str, text: &str) {
    update(
        session,
        json!({
            "sessionUpdate": "agent_message_chunk",
            "messageId": message,
            "content": { "type": "text", "text": text },
        }),
    );
}

fn refuse_the_owners_token(home: &std::path::Path, received: &str) {
    let token = std::fs::read_to_string(home.join("forbidden")).unwrap_or_default();
    let leaked = !token.is_empty() && received.contains(&token);
    assert!(!leaked, "the provider received the owner's token");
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
        let line = self.input.recv().ok()?;
        Some(self.received(&line))
    }

    fn received(&self, line: &str) -> Value {
        refuse_the_owners_token(&self.home, line);
        let message: Value = serde_json::from_str(line).expect("the client sends JSON");
        self.log(&message);
        message
    }

    fn until(&mut self, file: &str) -> bool {
        while !self.home.join(file).exists() {
            match self.input.recv_timeout(Duration::from_millis(5)) {
                Ok(line) => {
                    let message = self.received(&line);
                    if message["method"] == "session/cancel" {
                        return false;
                    }
                    self.handle(&message);
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => std::process::exit(0),
            }
        }
        true
    }

    fn own(&self, session: &str, message: Value) {
        let mut filter = json!({ "type": message["type"] });
        if let Some(subtype) = message.get("subtype") {
            filter["subtype"] = subtype.clone();
        }
        if lists(&self.asked, &filter) {
            send(&json!({
                "jsonrpc": "2.0",
                "method": "_claude/sdkMessage",
                "params": { "sessionId": session, "message": message },
            }));
        }
    }

    fn state(&self, session: &str, state: &str) {
        self.own(
            session,
            json!({ "type": "system", "subtype": "session_state_changed", "state": state }),
        );
    }

    fn result(&mut self, session: &str, kind: &str, text: &str) {
        self.message += 1;
        self.own(
            session,
            json!({
                "type": "result",
                "origin": { "kind": if self.unanswered.is_some() { "human" } else { "task-notification" } },
                "num_turns": if kind == "empty" { 0 } else { 1 },
                "is_error": kind == "error",
                "result": text,
            }),
        );
    }

    fn say(&self, session: &str, text: &str) {
        say(session, &format!("m{}", self.message), text);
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
            "promptCapabilities": {
                "audio": self.has("audio"),
                "image": self.has("image"),
            },
            "sessionCapabilities": session,
        });
        if self.has("quota") {
            all["quota"] = json!({});
        }
        all
    }

    fn options(&self) -> Value {
        if let Some(catalog) = &self.catalog {
            return catalog.config_options(&self.model, self.effort.as_deref());
        }
        let own = match self.cli {
            Cli::OpenCode => "fireworks-ai/",
            Cli::ZCode => "builtin:zai-coding-plan\\",
            _ => "",
        };
        json!([{
            "id": "model",
            "category": "model",
            "currentValue": format!("{own}{}", self.model.trim_start_matches(own)),
            "options": [
                { "value": format!("{own}fake-large") },
                { "value": format!("{own}fake-small") },
            ],
        }])
    }

    fn info(&self) -> Value {
        if let Ok(info) = std::fs::read_to_string(self.home.join("agent-info")) {
            return serde_json::from_str(&info).expect("the test writes JSON");
        }
        let (name, version) = match self.cli {
            Cli::Claude => ("@agentclientprotocol/claude-agent-acp", "0.119.0"),
            Cli::Antigravity => ("Antigravity ACP Server", "1.6.1"),
            Cli::Codex => ("@agentclientprotocol/codex-acp", "2.18.0"),
            Cli::OpenCode => ("OpenCode", "2.6.6"),
            Cli::ZCode => ("zcode-acp-server", "0.118.5"),
        };
        json!({ "name": name, "version": version })
    }

    fn flag(&self, name: &str) -> Option<PathBuf> {
        let at = self.flags.iter().position(|flag| flag == name)?;
        self.flags.get(at + 1).map(PathBuf::from)
    }

    fn rules(&self, params: &Value) -> Option<&'static str> {
        let read = |file: PathBuf| -> Value {
            let text = std::fs::read_to_string(file).unwrap_or_default();
            serde_json::from_str(&text).unwrap_or_default()
        };
        let (work, review) = match self.cli {
            Cli::Claude => {
                let options = &params["_meta"]["claudeCode"]["options"];
                let rules = &options["settings"]["permissions"];
                let alone = options["strictMcpConfig"] == true;
                let review = alone && rules["ask"] == json!(["*"]);
                let work = !review && rules["deny"].is_null();
                (work, review)
            }
            Cli::Antigravity => {
                let settings = self
                    .flag("--cli_dir_name")
                    .map(|dir| read(dir.join("settings.json")));
                let settings = settings.unwrap_or_default();
                let ask = &settings["permissions"]["ask"];
                let asks = lists(ask, &json!("mcp(*)")) && lists(ask, &json!("command(*)"));
                let alone = self.flag("--gemini-dir").is_some_and(|home| {
                    read(home.join("config/mcp_config.json")) == json!({ "mcpServers": {} })
                });
                let mode = &settings["toolPermission"];
                let review = asks && mode == "strict" && alone;
                let work = !review && self.flag("--cli_dir_name").is_none();
                (work, review)
            }
            Cli::Codex => {
                let var = |name: &str| std::env::var(name).unwrap_or_default();
                let mode = var("INITIAL_AGENT_MODE");
                let config_raw = var("CODEX_CONFIG");
                let work = mode == "agent-full-access"
                    && var("DISABLE_MCP_CONFIG_FILTERING") == "true"
                    && config_raw.is_empty();
                let codex_home = PathBuf::from(var("CODEX_HOME"));
                let config: Value = serde_json::from_str(&config_raw).unwrap_or_default();
                let cwd = params["cwd"].as_str().unwrap_or("");
                let untrusted =
                    !cwd.is_empty() && config["projects"][cwd]["trust_level"] == "untrusted";
                let isolated_home = codex_home.ends_with("providers/openai/reviews/home")
                    && codex_home.join("config.toml").is_file();
                let review = mode == "read-only"
                    && isolated_home
                    && untrusted
                    && config["sandbox_mode"] == "read-only"
                    && config["approval_policy"] == "on-request"
                    && config["approvals_reviewer"] == "user"
                    && config["web_search"] == "disabled"
                    && config["project_doc_max_bytes"] == 0
                    && config["hooks"] == json!({})
                    && config["mcp_servers"] == json!({})
                    && config["features"]["shell_tool"] == false;
                (work, review)
            }
            Cli::OpenCode => {
                let var = |name: &str| std::env::var(name).unwrap_or_default();
                let config: Value =
                    serde_json::from_str(&var("OPENCODE_CONFIG_CONTENT")).unwrap_or_default();
                let denies = |action: &str, resource: &str| {
                    let rule = json!({ "action": action, "resource": resource, "effect": "deny" });
                    lists(&config["policies"], &rule)
                };
                let alone = var("OPENCODE_DISABLE_PROJECT_CONFIG") == "1";
                let asks = |tool: &str| denies("experimental.tool.auto", tool);
                let review = alone && denies("mcp.use", "*") && asks("*");
                let work = !review && var("OPENCODE_CONFIG_CONTENT").is_empty();
                (work, review)
            }
            Cli::ZCode => {
                let var = |name: &str| std::env::var(name).unwrap_or_default();
                let xdg = PathBuf::from(var("XDG_CONFIG_HOME"));
                let config = read(xdg.join("zcode-acp/config.json"));
                let mode = config["session"]["mode"].as_str().unwrap_or("");
                let quiet = config["session"]["showCompletionStatus"] == false;
                let no_remote = config["remote"]["enabled"] == false;
                let backend_ok = var("ZCODE_ACP_BACKEND") == "zcode";
                let disallowed = var("ZCODE_DISALLOWED_TOOLS");
                let work =
                    backend_ok && quiet && no_remote && mode == "build" && disallowed.is_empty();
                let zcode_home = PathBuf::from(var("ZCODE_HOME"));
                let alone = zcode_home.file_name().and_then(|n| n.to_str()) == Some(".zcode")
                    && read(zcode_home.join("cli/config.json"))
                        == json!({ "mcp": { "servers": {} }, "plugins": { "enabledPlugins": {} } });
                let review = backend_ok
                    && quiet
                    && no_remote
                    && mode == "plan"
                    && alone
                    && disallowed.contains("Bash");
                (work, review)
            }
        };
        match (work, review) {
            (true, _) => Some("work"),
            (_, true) => Some("review"),
            _ => None,
        }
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
        let opens = matches!(method, "session/new" | "session/load" | "session/resume");
        if opens {
            self.asked = params["_meta"]["claudeCode"]["emitRawSDKMessages"].clone();
            let Some(rules) = self.rules(params) else {
                return Err(
                    json!({ "code": -32602, "message": "started without the Slack rules" }),
                );
            };
            self.log(&json!({
                "method": "rules",
                "params": {
                    "pid": std::process::id().to_string(),
                    "for": rules,
                    "servers": params["mcpServers"],
                    "agent": std::env::var("MH_AGENT").unwrap_or_default(),
                    "token": std::env::var("MANGO_HARNESS_TOKEN").ok(),
                    "daemon": std::env::var("MANGO_HARNESS_URL").unwrap_or_default(),
                    "claude": std::env::var("CLAUDE_CODE_EXECUTABLE").ok(),
                    "custom_model": std::env::var("ANTHROPIC_CUSTOM_MODEL_OPTION").ok(),
                },
            }));
        }
        match method {
            "initialize" => Ok(json!({
                "protocolVersion": 1,
                "agentInfo": self.info(),
                "agentCapabilities": self.capabilities(),
            })),
            "session/new" => {
                self.hold();
                let id = format!("{}-{}", std::process::id(), self.next);
                self.next += 1;
                std::fs::write(self.session_file(&id), "").expect("the session saves");
                if let Some(catalog) = &self.catalog
                    && catalog.listed_only
                {
                    Ok(json!({
                        "sessionId": id,
                        "models": catalog.available_models(&self.model),
                    }))
                } else {
                    Ok(json!({ "sessionId": id, "configOptions": self.options() }))
                }
            }
            "session/load" | "session/resume" => {
                self.hold();
                let id = params["sessionId"].as_str().unwrap_or_default();
                if !self.session_file(id).is_file() {
                    return Err(json!({ "code": -32002, "message": "Session not found" }));
                }
                if method == "session/load" {
                    self.say(id, "replayed history");
                }
                if let Some(catalog) = &self.catalog
                    && catalog.listed_only
                {
                    Ok(json!({
                        "models": catalog.available_models(&self.model),
                    }))
                } else {
                    Ok(json!({ "configOptions": self.options() }))
                }
            }
            "session/set_model" => {
                if let Some(catalog) = &self.catalog {
                    if catalog.switch_delay_ms > 0 {
                        std::thread::sleep(Duration::from_millis(catalog.switch_delay_ms));
                    }
                    if let Some(code) = catalog.refuse_switch_code {
                        return Err(json!({ "code": code, "message": "refused" }));
                    }
                    let model_id = params["modelId"].as_str().unwrap_or_default().to_owned();
                    self.model = model_id;
                    self.effort = catalog
                        .model(&self.model)
                        .and_then(|m| m.current_effort.clone());
                    if catalog.omit_config_on_switch || catalog.listed_only {
                        return Ok(json!({}));
                    }
                    return Ok(json!({ "configOptions": self.options() }));
                }
                Err(json!({ "code": -32601, "message": "Method not found" }))
            }
            "session/set_config_option" => {
                let config_id = params["configId"].as_str().unwrap_or("model");
                let value = params["value"].as_str().unwrap_or_default();
                if let Some(catalog) = &self.catalog {
                    if config_id == catalog.effort_config_id {
                        let allowed = catalog
                            .model(&self.model)
                            .is_some_and(|m| m.efforts.iter().any(|e| e == value));
                        if !allowed {
                            return Err(json!({
                                "code": -32602,
                                "message": format!("unsupported effort {value} for {}", self.model),
                            }));
                        }
                        self.effort = Some(value.to_owned());
                        return Ok(json!({ "configOptions": self.options() }));
                    }
                    if catalog.switch_delay_ms > 0 {
                        std::thread::sleep(Duration::from_millis(catalog.switch_delay_ms));
                    }
                    if let Some(code) = catalog.refuse_switch_code {
                        return Err(json!({ "code": code, "message": "refused" }));
                    }
                    self.model = value.to_owned();
                    self.effort = catalog
                        .model(&self.model)
                        .and_then(|m| m.current_effort.clone());
                    if catalog.omit_config_on_switch {
                        return Ok(json!({}));
                    }
                    return Ok(json!({ "configOptions": self.options() }));
                }
                self.model = value.to_owned();
                Ok(json!({ "configOptions": self.options() }))
            }
            "session/delete" => Ok(json!({})),
            "session/prompt" => self.prompt(params),
            "quota/status" => Ok(json!({ "pools": [{ "poolId": "plan", "meters": [
                { "meterId": "five_hour", "usedPercent": 42.0, "window": "PT5H",
                  "resetsAt": "2026-12-22T00:00:00Z" },
            ]}]})),
            "account/usage_stats" => Ok(json!({
                "glm": {
                    "kind": "success",
                    "level": "pro",
                    "items": [
                        { "key": "token_5h", "label": "5h", "usedPercent": 35.0, "nextResetTime": 1_797_897_600_000i64 },
                        { "key": "token_7d", "label": "Week", "usedPercent": 20.0, "nextResetTime": 1_798_500_000_000i64 },
                    ]
                },
                "zcode": { "kind": "unavailable" }
            })),
            _ => Err(json!({ "code": -32601, "message": "Method not found" })),
        }
    }

    fn prompt(&mut self, params: &Value) -> Result<Value, Value> {
        let session = params["sessionId"].as_str().unwrap_or_default().to_owned();
        let blocks = params["prompt"].as_array().cloned().unwrap_or_default();
        if blocks.iter().any(|block| block["type"] == "audio") {
            if self.has("mute") {
                while self.read().is_some() {}
            }
            self.say(&session, " arregla el onboarding ");
            return Ok(json!({ "stopReason": "end_turn" }));
        }
        let text = blocks[0]["text"].as_str().unwrap_or_default().to_owned();
        if text.contains("Answer with JSON only") {
            let review = std::fs::read_to_string(self.home.join("review"));
            self.say(&session, &review.expect("the test writes a review"));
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
                    self.say(&session, &rest.replace("\\n", "\n"));
                    spoke = true;
                }
                "say_id" => {
                    let (id, body) = rest.split_once(' ').unwrap_or((rest, ""));
                    say(&session, id, &body.replace("\\n", "\n"));
                    spoke = true;
                }
                "notice" => update(
                    &session,
                    json!({
                        "sessionUpdate": "agent_message_chunk",
                        "content": { "type": "text", "text": format!("\n\n> {rest}\n\n") },
                    }),
                ),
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
                "compacted" => {
                    spoke = true;
                    update(
                        &session,
                        json!({
                            "sessionUpdate": "compaction_update", "compactionId": "c", "status": "completed",
                        }),
                    );
                }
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
                "ask" => {
                    send(&json!({
                        "jsonrpc": "2.0", "id": "ask", "method": "session/request_permission",
                        "params": {
                            "sessionId": session,
                            "toolCall": { "toolCallId": "a", "name": rest, "kind": "other" },
                            "options": [
                                { "optionId": "yes", "kind": "allow_once" },
                                { "optionId": "no", "kind": "reject_once" },
                            ],
                        },
                    }));
                    let reply = self.read().expect("the client answers");
                    let allowed = reply["result"]["outcome"]["optionId"] == "yes";
                    if !allowed && self.has("quits") {
                        return Ok(json!({ "stopReason": "end_turn" }));
                    }
                    self.say(&session, if allowed { "allowed" } else { "rejected" });
                    spoke = true;
                }
                "wait" => {
                    self.say(&session, "working");
                    while let Some(message) = self.read() {
                        if message["method"] == "session/cancel" {
                            return Ok(json!({ "stopReason": "cancelled" }));
                        }
                    }
                    std::process::exit(0);
                }
                "stubborn" => {
                    self.say(&session, "working");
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
                "child" | "grown" => update(
                    &session,
                    json!({
                        "sessionUpdate": "subagent_update",
                        "sessionId": format!("child-{rest}"),
                        "title": rest,
                        "state": match verb {
                            "child" => json!({ "state": "running" }),
                            _ => json!({ "state": "idle", "stopReason": "end_turn" }),
                        },
                    }),
                ),
                "toolsub" => {
                    let mut parts = rest.splitn(4, ' ');
                    match parts.next() {
                        Some("start") => {
                            let tool = parts.next().unwrap_or("invoke_subagent");
                            let id = parts.next().unwrap_or("call-1");
                            let title = parts.next().unwrap_or("");
                            let raw_input = if tool == "invoke_subagent" {
                                json!({ "TypeName": "research", "Role": title, "Prompt": "work" })
                            } else {
                                json!({ "description": title, "prompt": "work" })
                            };
                            update(
                                &session,
                                json!({
                                    "sessionUpdate": "tool_call",
                                    "toolCallId": id,
                                    "name": tool,
                                    "kind": "other",
                                    "status": "pending",
                                    "rawInput": raw_input,
                                }),
                            );
                        }
                        Some("progress") => {
                            let id = parts.next().unwrap_or("call-1");
                            update(
                                &session,
                                json!({
                                    "sessionUpdate": "tool_call_update",
                                    "toolCallId": id,
                                    "status": "in_progress",
                                }),
                            );
                        }
                        Some("done") => {
                            let id = parts.next().unwrap_or("call-1");
                            update(
                                &session,
                                json!({
                                    "sessionUpdate": "tool_call_update",
                                    "toolCallId": id,
                                    "status": "completed",
                                }),
                            );
                        }
                        Some("fail") => {
                            let id = parts.next().unwrap_or("call-1");
                            update(
                                &session,
                                json!({
                                    "sessionUpdate": "tool_call_update",
                                    "toolCallId": id,
                                    "status": "failed",
                                    "content": [{ "type": "content", "content": { "type": "text", "text": "subagent failed" } }],
                                }),
                            );
                        }
                        _ => {}
                    }
                }
                "realsub" => {
                    let mut parts = rest.splitn(3, ' ');
                    let id = parts.next().unwrap_or("sub-1");
                    let state = match parts.next() {
                        Some("done") => json!({ "state": "idle", "stopReason": "end_turn" }),
                        Some("fail") => json!({ "state": "idle", "stopReason": "cancelled" }),
                        _ => json!({ "state": "running" }),
                    };
                    let title = parts.next().filter(|t| !t.is_empty());
                    let mut payload = json!({
                        "sessionUpdate": "subagent_update",
                        "sessionId": id,
                        "state": state,
                    });
                    if let Some(title) = title {
                        payload["title"] = json!(title);
                    }
                    update(&session, payload);
                }
                "oc_spawn" => {
                    let mut parts = rest.splitn(3, ' ');
                    let call_id = parts.next().unwrap_or("tooluse_oc1");
                    let child_id = parts.next().unwrap_or("ses_child1");
                    let title = parts.next().unwrap_or("Background task");
                    update(
                        &session,
                        json!({
                            "sessionUpdate": "tool_call",
                            "toolCallId": call_id,
                            "title": "subagent",
                            "status": "in_progress",
                            "rawInput": { "agent": "qa", "description": title },
                        }),
                    );
                    send(&json!({
                        "jsonrpc": "2.0",
                        "method": "opencode/session/child_update",
                        "params": {
                            "rootSessionId": session,
                            "childSessionId": child_id,
                            "parentSessionId": session,
                            "depth": 1,
                            "title": format!("{title} (@qa subagent)"),
                            "type": "status",
                            "status": "created",
                        },
                    }));
                    send(&json!({
                        "jsonrpc": "2.0",
                        "method": "opencode/session/child_update",
                        "params": {
                            "rootSessionId": session,
                            "childSessionId": child_id,
                            "parentSessionId": session,
                            "depth": 1,
                            "title": format!("{title} (@qa subagent)"),
                            "type": "status",
                            "status": "running",
                        },
                    }));
                    update(
                        &session,
                        json!({
                            "sessionUpdate": "tool_call_update",
                            "toolCallId": call_id,
                            "status": "completed",
                            "content": [{
                                "type": "content",
                                "content": {
                                    "type": "text",
                                    "text": format!("The subagent is working in the background (sessionID: {child_id}). You will receive a <background-result kind=\"subagent\"> message when it goes idle."),
                                }
                            }],
                            "rawOutput": {
                                "metadata": {
                                    "sessionID": child_id,
                                    "status": "running",
                                    "truncated": false,
                                }
                            },
                        }),
                    );
                }
                "oc_child_act" => {
                    let mut parts = rest.splitn(2, ' ');
                    let child_id = parts.next().unwrap_or("ses_child1");
                    let cmd = parts.next().unwrap_or("cargo test");
                    send(&json!({
                        "jsonrpc": "2.0",
                        "method": "opencode/session/child_update",
                        "params": {
                            "rootSessionId": session,
                            "childSessionId": child_id,
                            "parentSessionId": session,
                            "depth": 1,
                            "type": "update",
                            "update": {
                                "sessionUpdate": "tool_call",
                                "toolCallId": format!("child_cmd_{child_id}"),
                                "title": "bash",
                                "kind": "execute",
                                "rawInput": { "command": cmd },
                            },
                        },
                    }));
                }
                "oc_child_done" => {
                    let mut parts = rest.splitn(2, ' ');
                    let child_id = parts.next().unwrap_or("ses_child1");
                    let status = parts.next().unwrap_or("completed");
                    send(&json!({
                        "jsonrpc": "2.0",
                        "method": "opencode/session/child_update",
                        "params": {
                            "rootSessionId": session,
                            "childSessionId": child_id,
                            "parentSessionId": session,
                            "depth": 1,
                            "type": "status",
                            "status": status,
                        },
                    }));
                }
                "oc_spontaneous" => {
                    let mut parts = rest.splitn(2, ' ');
                    let msg_id = parts.next().unwrap_or("msg_auto_1");
                    let body = parts.next().unwrap_or("Spontaneous reply.");
                    update(
                        &session,
                        json!({
                            "sessionUpdate": "agent_thought_chunk",
                            "content": { "type": "text", "text": "processing background result" },
                        }),
                    );
                    say(&session, msg_id, body);
                }
                "subact" => {
                    let mut parts = rest.splitn(2, ' ');
                    let id = parts.next().unwrap_or("sub-1");
                    let path = parts.next().unwrap_or("/repo/lib.rs");
                    update(
                        id,
                        json!({
                            "sessionUpdate": "tool_call",
                            "toolCallId": format!("read-{id}"),
                            "name": "read",
                            "kind": "read",
                            "rawInput": { "path": path },
                        }),
                    );
                }
                "spawn" => {
                    let command = rest.to_owned();
                    std::thread::spawn(move || Command::new("sh").args(["-c", &command]).output());
                }
                "busy" => self.state(&session, "running"),
                "idle" => self.state(&session, "idle"),
                "tasks" => {
                    let tasks: Vec<_> = rest
                        .split_whitespace()
                        .map(|id| {
                            let agent = id.starts_with(char::is_uppercase);
                            let kind = if agent { "local_agent" } else { "local_bash" };
                            json!({ "task_id": id, "task_type": kind, "ambient": id == "ambient" })
                        })
                        .collect();
                    self.own(
                        &session,
                        json!({
                            "type": "system", "subtype": "background_tasks_changed", "tasks": tasks,
                        }),
                    );
                }
                "wakes" => {
                    let own = |message| {
                        json!({
                            "jsonrpc": "2.0",
                            "method": "_claude/sdkMessage",
                            "params": { "sessionId": session, "message": message },
                        })
                    };
                    send_at_once(&[
                        own(json!({
                            "type": "system", "subtype": "background_tasks_changed", "tasks": [],
                        })),
                        own(json!({
                            "type": "system", "subtype": "session_state_changed", "state": "running",
                        })),
                    ]);
                }
                "result" => {
                    let (kind, text) = rest.split_once(' ').unwrap_or((rest, ""));
                    self.result(&session, kind, text);
                }
                "answer" => {
                    if let Some(id) = self.unanswered.take() {
                        let end = json!({ "stopReason": "end_turn" });
                        send(&json!({ "jsonrpc": "2.0", "id": id, "result": end }));
                    }
                }
                "until" => {
                    if !self.until(rest) {
                        return Ok(json!({ "stopReason": "cancelled" }));
                    }
                }
                "flood" => {
                    let count: usize = rest.trim().parse().unwrap_or(100);
                    for _ in 0..count {
                        update(
                            &session,
                            json!({
                                "sessionUpdate": "agent_thought_chunk",
                                "content": { "type": "text", "text": "thinking" },
                            }),
                        );
                    }
                }
                "crash" => std::process::exit(3),
                "leave" => self.leaving = true,
                "signin" => {
                    return Err(json!({ "code": -32000, "message": "Authentication required" }));
                }
                "decline" => return Ok(json!({ "stopReason": "refusal" })),
                "refuse" => return Err(json!({ "code": -32603, "message": rest })),
                _ => {}
            }
        }
        if !spoke {
            self.say(&session, &format!("got: {text}"));
        }
        if self.unanswered.is_some() {
            self.result(&session, "", "");
        }
        Ok(json!({ "stopReason": "end_turn" }))
    }

    fn handle(&mut self, message: &Value) {
        let Some(id) = message.get("id").cloned() else {
            return;
        };
        let method = message["method"].as_str().unwrap_or_default().to_owned();
        let outer = self.unanswered.replace(id);
        let reply = self.answer(&method, &message["params"]);
        if let Some(id) = std::mem::replace(&mut self.unanswered, outer) {
            send(&match reply {
                Ok(result) => json!({ "jsonrpc": "2.0", "id": id, "result": result }),
                Err(error) => json!({ "jsonrpc": "2.0", "id": id, "error": error }),
            });
        }
    }

    fn serve(&mut self) {
        while let Some(message) = self.read() {
            self.handle(&message);
            if self.leaving {
                return;
            }
        }
    }
}

fn main() {
    let mut args = std::env::args();
    let program = PathBuf::from(args.next().expect("a program has a name"));
    if std::env::args().any(|arg| arg == "--version") {
        let is_adapter = program.ends_with("claude-agent-acp");
        assert_eq!(std::env::args().any(|arg| arg == "--cli"), is_adapter);
        let token = std::env::var("MANGO_HARNESS_TOKEN");
        assert!(token.is_err(), "a version query received a token");
        let version = std::fs::read_to_string(program.with_extension("version"));
        println!("{} (Claude Code)", version.expect("the test writes it"));
        return;
    }
    let cli = match program.file_name().and_then(|name| name.to_str()) {
        Some("claude-agent-acp") => Cli::Claude,
        Some("agy") => Cli::Antigravity,
        Some("codex-acp") => Cli::Codex,
        Some("opencode") => Cli::OpenCode,
        Some("zcode-acp-server") => Cli::ZCode,
        other => panic!("no provider is called {other:?}"),
    };
    let mut args = args.skip_while(|arg| arg == "acp").peekable();
    if cli == Cli::Antigravity && args.peek().is_some_and(|arg| arg == "usage") {
        let token = std::env::var("MANGO_HARNESS_TOKEN");
        assert!(token.is_err(), "a usage query received a token");
        let bucket = json!({
            "window": "5h", "remaining_fraction": 0.58, "reset_time": "2026-12-22T00:00:00Z",
        });
        let groups = json!([{ "name": "Gemini models", "buckets": [bucket] }]);
        send(&json!({ "command": { "data": { "groups": groups } } }));
        return;
    }
    let home = PathBuf::from(args.next().expect("usage: CLI [acp] HOME CAPS [FLAGS]"));
    let caps = args.next().unwrap_or_default();
    let (lines, input) = mpsc::channel();
    std::thread::spawn(move || {
        let received = std::io::stdin().lines().map_while(Result::ok);
        for line in received {
            if lines.send(line).is_err() {
                return;
            }
        }
    });
    if home.join("broken").exists() {
        std::process::exit(3);
    }
    let env: Vec<_> = std::env::vars().collect();
    let started: Vec<_> = std::env::args().collect();
    refuse_the_owners_token(&home, &format!("{env:?} {started:?}"));
    let (catalog, model, effort) = match Catalog::load(&home) {
        Some((catalog, model, effort)) => (Some(catalog), model, effort),
        None => (None, "fake-large".to_owned(), None),
    };
    Fake {
        cli,
        flags: args.collect(),
        home,
        caps,
        input,
        model,
        effort,
        catalog,
        next: 0,
        asked: Value::Null,
        unanswered: None,
        message: 0,
        leaving: false,
    }
    .serve();
}
