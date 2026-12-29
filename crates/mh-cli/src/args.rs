use std::path::PathBuf;

use clap::{Args, Parser, Subcommand};

#[derive(Debug, Parser)]
#[command(
    name = "mh",
    version,
    about = "Dispatch and report work in Mango Harness"
)]
pub struct Cli {
    #[command(subcommand)]
    pub verb: Verb,
}

#[derive(Debug, Subcommand)]
pub enum Verb {
    /// List the project folders
    Projects,
    /// List the agents and what each one is doing
    Status {
        /// Include finished/archived agents in the list
        #[arg(long)]
        all: bool,
        /// Show only finished/archived agents
        #[arg(long)]
        finished: bool,
    },
    /// Inspect active and recent subagents for the Chief or an agent
    Subagents {
        /// Optional deployed agent or bot id/name
        agent: Option<String>,
        /// Show only the Chief's subagents
        #[arg(long)]
        chief: bool,
    },
    /// Read messages from the Chief chat (supports pagination for long histories)
    Chat {
        /// Maximum number of messages to fetch (default 50)
        #[arg(long)]
        limit: Option<usize>,
        /// Fetch messages older than this message id
        #[arg(long)]
        before: Option<String>,
        /// Fetch the entire chat history page by page
        #[arg(long)]
        all: bool,
    },
    /// Read messages from a deployed agent or bot chat (supports pagination)
    Messages {
        agent: String,
        /// Maximum number of messages to fetch (default 50)
        #[arg(long)]
        limit: Option<usize>,
        /// Fetch messages older than this message id
        #[arg(long)]
        before: Option<String>,
        /// Fetch the entire chat history page by page
        #[arg(long)]
        all: bool,
    },
    /// Read the full PR or gate diff for a deployed agent on demand
    Diff { agent: String },
    /// Deploy an agent in a folder
    Dispatch {
        /// The folder, for example '#kinal-web'
        folder: String,
        /// The whole task for the agent, or '-' to read raw text from stdin
        #[arg(allow_hyphen_values = true)]
        task: String,
        /// The provider that runs the task
        #[arg(long)]
        provider: Option<String>,
        /// Optional model override
        #[arg(long)]
        model: Option<String>,
        /// Optional effort override
        #[arg(long)]
        effort: Option<String>,
        /// Saved reusable agent id or name from Settings > Agents
        #[arg(long)]
        agent: Option<String>,
        /// Optional short display name for the deployed agent (derived from the task when omitted)
        #[arg(long)]
        name: Option<String>,
        /// Optional avatar override as shape[:color[:expression]] (e.g. shield:#8fb3f5:focused)
        #[arg(long)]
        avatar: Option<String>,
    },
    /// Send a live message or note to a working or idle agent
    Send { agent: String, text: String },
    /// Manage saved reusable agents in Settings
    #[command(subcommand)]
    Agent(AgentVerb),
    /// Manage persistent bots and their memories
    #[command(subcommand)]
    Bot(BotVerb),
    /// Manage recurring tasks for bots and bot groups
    #[command(subcommand, alias = "tasks")]
    Task(TaskVerb),
    /// Manage persistent bot groups
    #[command(subcommand)]
    Group(GroupVerb),
    /// Manage project folders in Settings
    #[command(subcommand)]
    Project(ProjectVerb),
    /// Manage MCP connectors
    #[command(subcommand)]
    Connector(ConnectorVerb),
    /// Manage event watchers in Settings > Connectors > Watchers
    #[command(subcommand)]
    Watcher(WatcherVerb),
    /// Inspect and configure providers in Settings > Providers
    #[command(subcommand, alias = "providers")]
    Provider(ProviderVerb),
    /// Inspect or stop live session sidecars
    #[command(subcommand, alias = "sessions")]
    Session(SessionVerb),
    /// Manage the local Mango Harness daemon
    #[command(subcommand)]
    Daemon(DaemonVerb),
    /// Inspect inline chat media references, attachments, and local media previewability
    #[command(subcommand)]
    Media(MediaVerb),
    /// Inspect push notification delivery state and registered devices
    #[command(subcommand)]
    Push(PushVerb),
    /// Inspect full harness state (agents, groups, projects, journeys, providers, connectors)
    State,
    /// Report the progress of this agent
    Report {
        /// The state in a few words
        text: Option<String>,
        /// Progress from 0 to 100
        #[arg(long)]
        progress: Option<u8>,
    },
    /// Ask for the owner's approval with the diff of the worktree
    Gate(GateArgs),
    /// Show the pull request of this branch in the panel
    Pr,
    /// Show visual evidence in the panel
    Evidence(EvidenceArgs),
    /// Approve an agent's open gate or its pull request
    Approve {
        agent: String,
        /// The id of the gate the owner saw (mh status shows it)
        #[arg(long)]
        gate: Option<String>,
    },
    /// Send a note to an agent, for a review or after it finished
    Changes {
        agent: String,
        note: String,
        /// The id of the gate the owner saw (mh status shows it)
        #[arg(long)]
        gate: Option<String>,
    },
    /// Read the whole last message of an agent
    Answer { agent: String },
    /// Stop an agent
    Stop { agent: String },
    /// Recover a finished agent back into the active list and optionally send a follow-up message
    Resume {
        agent: String,
        /// Optional follow-up note to resume the agent's session immediately
        text: Option<String>,
    },
    /// Take a finished agent off the panel
    Dismiss { agent: String },
    /// Publish screen captures for the owner to review
    #[command(subcommand)]
    Journey(JourneyVerb),
    /// Inspect or toggle global self-learning (applies across all bots)
    Learning {
        /// on / off / true / false (omit to inspect)
        state: Option<String>,
    },
    /// Read or add memories of a folder
    #[command(alias = "memory")]
    Memories {
        /// Folder (e.g. '#shield') to read, or 'add' to create a memory
        first: String,
        /// Project folder when using 'add'
        folder: Option<String>,
        /// Entry text when using 'add'
        text: Option<String>,
        /// Category: decision, avoided_mistake, or lesson
        #[arg(long, default_value = "lesson")]
        category: String,
    },
    /// Read or add wiki entries of a folder
    Wiki {
        /// Folder (e.g. '#shield') to read, or 'add' to create a wiki entry
        first: String,
        /// Project folder when using 'add'
        folder: Option<String>,
        /// Entry text when using 'add'
        text: Option<String>,
        /// Category: decision, avoided_mistake, or lesson
        #[arg(long, default_value = "lesson")]
        category: String,
    },
}

#[derive(Debug, Args)]
pub struct SaveAgentArgs {
    /// Agent id slug (e.g. reviewer)
    pub id: String,
    /// Display name (e.g. Reviewer)
    pub name: String,
    /// Provider id (anthropic, openai, google, opencode, zcode)
    #[arg(long)]
    pub provider: String,
    #[arg(long, default_value = "")]
    pub model: String,
    #[arg(long, default_value = "")]
    pub effort: String,
    #[arg(long, default_value = "")]
    pub instructions: String,
    #[arg(long, default_value = "bean")]
    pub shape: String,
    #[arg(long, default_value = "durazno")]
    pub color: String,
    #[arg(long, default_value = "neutral")]
    pub expression: String,
    #[arg(long)]
    pub project: Option<String>,
}

#[derive(Debug, Subcommand)]
pub enum AgentVerb {
    /// List saved reusable agents
    List,
    /// Create or update a reusable agent
    Save(Box<SaveAgentArgs>),
    /// Remove a saved reusable agent
    Remove { id: String },
}

#[derive(Debug, Args)]
pub struct SaveBotArgs {
    /// Display name (e.g. Sol)
    pub name: String,
    /// Optional existing bot id to update
    #[arg(long)]
    pub id: Option<String>,
    /// Short role description (e.g. "Growth analyst")
    #[arg(long)]
    pub role: Option<String>,
    /// Project folder (e.g. "#sonata")
    #[arg(long)]
    pub project: String,
    /// Provider id (anthropic, openai, google, opencode, zcode)
    #[arg(long)]
    pub provider: String,
    /// Optional model id
    #[arg(long)]
    pub model: Option<String>,
    /// Optional effort level
    #[arg(long)]
    pub effort: Option<String>,
    /// Avatar shape (flower, slender, pocket, petal, star, heart, cloud, diamond, shield)
    #[arg(long)]
    pub shape: Option<String>,
    /// Avatar color hex or preset
    #[arg(long)]
    pub color: Option<String>,
    /// Avatar expression (neutral, happy, thinking, ...)
    #[arg(long)]
    pub expression: Option<String>,
    /// Bot soul (character and tone)
    #[arg(long)]
    pub soul: Option<String>,
    /// Extra instructions for this bot
    #[arg(long)]
    pub instructions: Option<String>,
    /// Bot-specific rules injected into this bot and its deployed agents
    #[arg(long)]
    pub rules: Option<String>,
    /// Notify owner when tasks finish or bot replies in groups
    #[arg(long, value_name = "BOOL", action = clap::ArgAction::Set)]
    pub notifications: Option<bool>,
    /// Whether the bot is paused
    #[arg(long, value_name = "BOOL", action = clap::ArgAction::Set)]
    pub paused: Option<bool>,
    /// Pin this bot to the top 3 mascot grid
    #[arg(long, value_name = "BOOL", action = clap::ArgAction::Set)]
    pub pinned: Option<bool>,
    /// Deprecated: self-learning is global-only; use `mh learning on|off`
    #[arg(long = "self-learning", value_name = "BOOL", action = clap::ArgAction::Set)]
    pub self_learning: Option<bool>,
    /// Override local CLI configuration via Mango Harness single source of truth
    #[arg(long = "override-local", value_name = "BOOL", action = clap::ArgAction::Set)]
    pub override_local_setup: Option<bool>,
}

#[derive(Debug, Subcommand)]
pub enum BotMemoryVerb {
    /// List a bot's saved memories
    List { bot: String },
    /// Add or update a memory for a bot
    Add {
        bot: String,
        text: String,
        #[arg(long)]
        id: Option<String>,
        /// Category: decision, avoided_mistake, or lesson
        #[arg(long)]
        category: Option<String>,
        /// Optional name of the deployed agent that distilled this memory
        #[arg(long = "from-agent")]
        from_agent: Option<String>,
    },
    /// Remove a memory from a bot
    Remove { bot: String, id: String },
}

#[derive(Debug, Subcommand)]
pub enum BotWikiVerb {
    /// List a bot's private wiki pages
    List { bot: String },
    /// Add or update a private wiki page for a bot
    Add {
        bot: String,
        title: String,
        content: String,
        #[arg(long)]
        id: Option<String>,
        #[arg(long = "updated-by")]
        updated_by: Option<String>,
    },
    /// Remove a wiki page from a bot
    Remove { bot: String, id: String },
}

#[derive(Debug, Subcommand)]
pub enum BotVerb {
    /// List persistent bots
    List,
    /// Create or update a persistent bot
    Save(Box<SaveBotArgs>),
    /// Pause a bot and its recurring runs
    Pause { bot: String },
    /// Resume a paused bot
    Resume { bot: String },
    /// Pin a bot to the top of the Bots list
    Pin { bot: String },
    /// Unpin a bot from the top of the Bots list
    Unpin { bot: String },
    /// Reorder top-level bots and bot groups within the pinned or unpinned section
    Reorder {
        /// Reorder within the pinned section instead of the unpinned section
        #[arg(long)]
        pinned: bool,
        /// Ordered list of top-level item ids or names (optionally prefixed with bot: or group:)
        #[arg(required = true)]
        items: Vec<String>,
    },
    /// Toggle notifications for a bot
    Notifications {
        bot: String,
        /// on / off / true / false
        state: String,
    },
    /// Change a bot's live provider, model, or effort
    Provider {
        bot: String,
        provider: String,
        #[arg(long)]
        model: Option<String>,
        #[arg(long)]
        effort: Option<String>,
    },
    /// Send a chat message to a bot
    Send {
        bot: String,
        #[arg(default_value = "")]
        text: String,
        /// Attach a local file (repeat for multiple files)
        #[arg(long = "attach")]
        attachments: Vec<PathBuf>,
    },
    /// List deployed agents dispatched by a persistent bot
    Agents {
        bot: String,
        /// Include archived deployed agents
        #[arg(long)]
        all: bool,
    },
    /// Read messages from a bot's persistent chat
    Messages {
        bot: String,
        /// Maximum number of messages to fetch
        #[arg(long)]
        limit: Option<usize>,
        /// Fetch messages older than this message id
        #[arg(long)]
        before: Option<String>,
        /// Fetch the entire chat history page by page
        #[arg(long)]
        all: bool,
    },
    /// Manage a bot's persistent memory entries
    #[command(subcommand)]
    Memory(BotMemoryVerb),
    /// Manage a bot's private wiki pages
    #[command(subcommand)]
    Wiki(BotWikiVerb),
    /// Inspect or update a bot's rules and local-setup override
    Rules {
        bot: String,
        /// Replace the bot's rules text
        #[arg(long)]
        set: Option<String>,
        /// Override local CLI configuration via Mango Harness
        #[arg(long = "override-local", value_name = "BOOL", action = clap::ArgAction::Set)]
        override_local: Option<bool>,
    },
    /// Inspect a bot's memories/wiki counts and the global self-learning state
    Learning {
        bot: String,
        /// Deprecated per-bot toggle (self-learning is global-only; use `mh learning`)
        state: Option<String>,
    },
    /// Direct unrestricted handoff from one bot to another
    Handoff {
        from_bot: String,
        to_bot: String,
        text: String,
    },
    /// Remove a persistent bot
    Remove { bot: String },
}

#[derive(Debug, Args)]
pub struct SaveTaskArgs {
    /// Task name (e.g. "Morning recap")
    pub name: String,
    /// Optional existing task id to update
    #[arg(long)]
    pub id: Option<String>,
    /// Instruction prompt sent when the task runs
    #[arg(long)]
    pub prompt: String,
    /// Target bot id or name
    #[arg(long, conflicts_with = "group")]
    pub bot: Option<String>,
    /// Target bot group id or name
    #[arg(long, conflicts_with = "bot")]
    pub group: Option<String>,
    /// Optional reusable agent profile id or name from Settings > Agents
    #[arg(long = "agent-profile")]
    pub agent_profile: Option<String>,
    /// Assignee bot ids or names for a group task (empty means everyone)
    #[arg(long = "assignee")]
    pub assignees: Vec<String>,
    /// Schedule preset: daily, weekdays, weekly, monthly, custom
    #[arg(long, default_value = "daily")]
    pub preset: String,
    /// Comma-separated weekday indices (0=Mon..6=Sun) or days of month (1..=31 for monthly)
    #[arg(long)]
    pub days: Option<String>,
    /// Hour (0-23)
    #[arg(long, default_value_t = 9)]
    pub hour: u8,
    /// Minute (0-59)
    #[arg(long, default_value_t = 0)]
    pub minute: u8,
    /// Interval in hours for custom repeating tasks (e.g. 4)
    #[arg(long = "interval-hours")]
    pub interval_hours: Option<u8>,
    /// Window start hour (0-23) for interval tasks
    #[arg(long = "window-start")]
    pub window_start: Option<u8>,
    /// Window end hour (0-23) for interval tasks
    #[arg(long = "window-end")]
    pub window_end: Option<u8>,
    /// Time zone (e.g. America/Mexico_City or CDMX)
    #[arg(long, default_value = "America/Mexico_City")]
    pub timezone: String,
    /// Whether the task is enabled
    #[arg(long, value_name = "BOOL", action = clap::ArgAction::Set)]
    pub enabled: Option<bool>,
    /// Notify owner when the task finishes
    #[arg(long, value_name = "BOOL", action = clap::ArgAction::Set)]
    pub notify: Option<bool>,
}

#[derive(Debug, Subcommand)]
pub enum TaskVerb {
    /// List recurring tasks across bots and groups
    List {
        /// Filter by bot id/name
        #[arg(long)]
        bot: Option<String>,
        /// Filter by group id/name
        #[arg(long)]
        group: Option<String>,
    },
    /// Create or update a recurring task
    Save(Box<SaveTaskArgs>),
    /// Enable or pause a recurring task
    Toggle { id: String, state: String },
    /// Enable a paused recurring task
    Enable { id: String },
    /// Pause an active recurring task
    Disable { id: String },
    /// Trigger a recurring task immediately
    Run { id: String },
    /// Show recent execution history for a recurring task
    History { id: String },
    /// Remove a recurring task
    Remove { id: String },
}

#[derive(Debug, Subcommand)]
pub enum GroupVerb {
    /// List persistent bot groups
    List,
    /// Create or update a persistent bot group
    Save {
        name: String,
        /// Optional existing group id to update
        #[arg(long)]
        id: Option<String>,
        /// Optional Supervisor bot id or name
        #[arg(long)]
        chief: Option<String>,
        /// Member bot ids/names (repeat for multiple)
        #[arg(long = "member")]
        members: Vec<String>,
        /// Group rules or instructions shared with every member
        #[arg(long)]
        rules: Option<String>,
        /// Project folder id or name for this group (for example '#sonata')
        #[arg(long)]
        project: Option<String>,
        /// Deprecated compatibility flag (all groups are bot groups)
        #[arg(long = "bot-group", hide = true)]
        bot_group: bool,
        /// Notify owner when bots reply in this group
        #[arg(long, value_name = "BOOL", action = clap::ArgAction::Set)]
        notifications: Option<bool>,
    },
    /// Remove a persistent group
    Remove { id: String },
    /// Pin a group to the top of the Bots list
    Pin { group: String },
    /// Unpin a group from the top of the Bots list
    Unpin { group: String },
    /// Toggle push notifications for a group
    Notifications {
        group: String,
        /// on / off / true / false
        state: String,
    },
    /// Assign a bot to a bot group
    AddBot {
        group: String,
        bot: String,
        /// Optional zero-based position in the group's member list
        #[arg(long)]
        position: Option<usize>,
    },
    /// Remove a bot from a bot group
    RemoveBot {
        group: String,
        bot: String,
        /// Confirm removing a bot even when it is Supervisor or assigned to group tasks
        #[arg(long)]
        force: bool,
    },
    /// Reorder member bots inside a bot group
    ReorderMembers {
        group: String,
        #[arg(required = true)]
        members: Vec<String>,
    },
    /// Send a message to a group (delivered to members even while working)
    Send {
        group: String,
        #[arg(default_value = "")]
        text: String,
        /// Attach a local file (repeat for multiple files)
        #[arg(long = "attach")]
        attachments: Vec<PathBuf>,
    },
    /// Read messages in a group chat
    Messages {
        group: String,
        /// Maximum number of messages to fetch
        #[arg(long)]
        limit: Option<usize>,
        /// Fetch messages older than this message id
        #[arg(long)]
        before: Option<String>,
        /// Fetch the entire chat history page by page
        #[arg(long)]
        all: bool,
    },
    /// Inspect live working status of a bot group and its Group Chief
    Status { group: String },
}

#[derive(Debug, Subcommand)]
pub enum ProjectVerb {
    /// List project folders
    List,
    /// Add or update a project folder
    Save {
        id: String,
        name: String,
        path: String,
        #[arg(long, default_value = "")]
        instructions: String,
    },
    /// Remove a project folder
    Remove { id: String },
}

#[derive(Debug, Args)]
pub struct CredentialArgs {
    /// Read bearer token from this environment variable
    #[arg(long, value_name = "ENV", conflicts_with = "token_stdin")]
    pub token_env: Option<String>,
    /// Read bearer token from stdin
    #[arg(long, conflicts_with = "token_env")]
    pub token_stdin: bool,
    /// Read HTTP header value from an environment variable (NAME=ENV)
    #[arg(long = "header-env", value_name = "NAME=ENV")]
    pub header_env: Vec<String>,
    /// Read stdio environment variable value from an environment variable (NAME=ENV)
    #[arg(long = "var-env", value_name = "NAME=ENV")]
    pub var_env: Vec<String>,
    /// OAuth client id (not secret)
    #[arg(long, value_name = "ID")]
    pub client_id: Option<String>,
    /// Read OAuth client secret from this environment variable
    #[arg(long, value_name = "ENV")]
    pub client_secret_env: Option<String>,
}

#[derive(Debug, Args)]
pub struct AddConnectorArgs {
    /// Display name (the server id is derived from this name)
    pub name: String,
    /// Remote Streamable HTTP MCP URL
    #[arg(
        long,
        value_name = "URL",
        conflicts_with_all = ["command", "args"],
        required_unless_present = "command"
    )]
    pub url: Option<String>,
    /// Stdio executable command
    #[arg(
        long,
        value_name = "CMD",
        conflicts_with = "url",
        required_unless_present = "url"
    )]
    pub command: Option<String>,
    /// Argument for the stdio command (repeat for multiple)
    #[arg(
        long = "arg",
        value_name = "ARG",
        requires = "command",
        allow_hyphen_values = true
    )]
    pub args: Vec<String>,
    /// Whether the connector is exposed to agents (defaults to true)
    #[arg(long, value_name = "BOOL", action = clap::ArgAction::Set)]
    pub exposed: Option<bool>,
    #[command(flatten)]
    pub credentials: CredentialArgs,
}

#[derive(Debug, Args)]
pub struct ConnectConnectorArgs {
    /// Connector id or name
    pub server: String,
    #[command(flatten)]
    pub credentials: CredentialArgs,
}

#[derive(Debug, Subcommand)]
pub enum ConnectorVerb {
    /// List configured MCP connectors
    List,
    /// Add a remote or stdio MCP connector
    Add(AddConnectorArgs),
    /// Connect or reconnect an MCP connector
    Connect(ConnectConnectorArgs),
    /// Expose a connector to agents
    Expose { server: String },
    /// Hide a connector from agents
    Hide { server: String },
    /// List tools discovered on a connector
    Tools { server: String },
    /// Enable a tool on a connector
    #[command(name = "enable-tool")]
    EnableTool { server: String, tool: String },
    /// Disable a tool on a connector
    #[command(name = "disable-tool")]
    DisableTool { server: String, tool: String },
    /// Remove a custom connector or disconnect a catalog connector
    #[command(alias = "disconnect")]
    Remove { server: String },
}

#[derive(Debug, Args)]
pub struct SaveWatcherArgs {
    /// Watcher id slug (e.g. sentry-prod)
    pub id: String,
    /// Display name (e.g. "Sentry Prod")
    pub name: String,
    /// Event source: webhook, github, sentry, or slack
    #[arg(long, value_name = "SOURCE")]
    pub source: Option<String>,
    /// MCP connector id/name, '<connector>:<tool>', direct MCP URL ('<url>' or '<url>#<tool>'), or webhook label
    #[arg(long, value_name = "CONNECTOR")]
    pub connector: Option<String>,
    /// Event filter expression (e.g. "level:fatal OR error.unhandled")
    #[arg(long, value_name = "EXPR")]
    pub filter: Option<String>,
    /// Comma-separated events to listen to (Slack: dm,mention,channel_messages; GitHub: pull_request,issues,check_run,push,release; Sentry: error,issue,metric_alert; empty resets to defaults)
    #[arg(long, alias = "event", value_name = "EVENTS")]
    pub events: Option<String>,
    /// Comma-separated Slack channel names or IDs to restrict `channel_messages` (e.g. "#general,C0123ABC"; empty monitors all accessible public and private channels)
    #[arg(long, alias = "channel", value_name = "CHANNELS")]
    pub channels: Option<String>,
    /// Debounce window in seconds (1..=3600)
    #[arg(long, value_name = "SECS")]
    pub debounce: Option<u64>,
    /// MCP polling interval in seconds (0 disables polling; 1..=3600 enables periodic polling; default 30)
    #[arg(long = "poll-secs", value_name = "SECS")]
    pub poll_secs: Option<u64>,
    /// Provider id used for triage (anthropic, openai, google, opencode, zcode)
    #[arg(long, value_name = "PROVIDER")]
    pub provider: Option<String>,
    /// Model id used for triage
    #[arg(long, value_name = "MODEL")]
    pub model: Option<String>,
    /// Effort level used for triage
    #[arg(long, value_name = "EFFORT")]
    pub effort: Option<String>,
    /// Target project folder (e.g. '#mango-harness')
    #[arg(long, value_name = "PROJECT")]
    pub project: Option<String>,
    /// Scope this watcher to a specific bot id or name
    #[arg(long, value_name = "BOT")]
    pub bot: Option<String>,
    /// Optional reusable evaluator agent profile id or name
    #[arg(long = "evaluator-agent", value_name = "AGENT")]
    pub evaluator_agent: Option<String>,
    /// Summarize passed events into a concise digest before delivering (defaults to true)
    #[arg(long, value_name = "BOOL", action = clap::ArgAction::Set)]
    pub summarize: Option<bool>,
    /// Custom triage/action instructions for this watcher (pass empty string to clear)
    #[arg(long, value_name = "TEXT", conflicts_with = "instructions_stdin")]
    pub instructions: Option<String>,
    /// Read watcher instructions from stdin
    #[arg(long, conflicts_with = "instructions", conflicts_with = "secret_stdin")]
    pub instructions_stdin: bool,
    /// Routing policy: notify_chief_if_actionable, always_notify_chief, or dispatch_to_project
    #[arg(long, alias = "routing", value_name = "ROUTE")]
    pub route: Option<String>,
    /// Route matching updates as live notes to active running agents before launching a new one (defaults to true)
    #[arg(
        long = "update-active-agents",
        value_name = "BOOL",
        action = clap::ArgAction::Set
    )]
    pub update_active_agents: Option<bool>,
    /// Whether the watcher is enabled (defaults to true for new watchers)
    #[arg(long, value_name = "BOOL", action = clap::ArgAction::Set)]
    pub enabled: Option<bool>,
    /// Read webhook signing secret from this environment variable
    #[arg(long, value_name = "ENV", conflicts_with = "secret_stdin")]
    pub secret_env: Option<String>,
    /// Read webhook signing secret from stdin
    #[arg(
        long,
        conflicts_with = "secret_env",
        conflicts_with = "instructions_stdin"
    )]
    pub secret_stdin: bool,
}

#[derive(Debug, Subcommand)]
pub enum WatcherVerb {
    /// List configured event watchers (no secrets shown)
    List {
        /// Filter watchers scoped to a specific bot id or name
        #[arg(long)]
        bot: Option<String>,
    },
    /// Inspect full details and active-agent routing candidates of a watcher
    #[command(alias = "inspect")]
    Show {
        /// Watcher id or name
        id: String,
    },
    /// Create or update an event watcher
    Save(Box<SaveWatcherArgs>),
    /// Enable or pause a watcher (`on` / `off` / `enable` / `disable`)
    Toggle {
        /// Watcher id or name
        id: String,
        /// Target state: on, off, enable, disable, true, or false
        state: String,
    },
    /// Enable a paused watcher
    Enable {
        /// Watcher id or name
        id: String,
    },
    /// Pause an enabled watcher
    Disable {
        /// Watcher id or name
        id: String,
    },
    /// Remove a watcher
    Remove {
        /// Watcher id or name
        id: String,
    },
}

#[derive(Debug, Args)]
pub struct SetProviderArgs {
    /// Provider id (anthropic, google, openai, opencode, zcode)
    pub id: String,
    /// Enable or disable the provider
    #[arg(long, value_name = "BOOL", action = clap::ArgAction::Set)]
    pub enabled: Option<bool>,
    /// Override CLI command (pass empty string to restore default)
    #[arg(long, value_name = "CMD")]
    pub command: Option<String>,
    /// Default model id (pass empty string to clear)
    #[arg(long, value_name = "MODEL")]
    pub model: Option<String>,
    /// Default reasoning effort (pass empty string to clear)
    #[arg(long, value_name = "EFFORT")]
    pub effort: Option<String>,
}

#[derive(Debug, Subcommand)]
pub enum ProviderRegistryVerb {
    /// List entries from the synced provider registry catalog
    List,
    /// Sync catalog entries from the remote registry
    Sync,
    /// Install a provider from the registry
    Install { id: String },
    /// Update an installed registry provider
    Update { id: String },
}

#[derive(Debug, Subcommand)]
pub enum ProviderVerb {
    /// List configured and detected providers
    List,
    /// Refresh provider availability, models, commands, and usage
    Refresh,
    /// Update provider settings (enabled, command, default model/effort)
    Set(SetProviderArgs),
    /// Inspect, sync, install, or update providers from the registry catalog
    #[command(subcommand)]
    Registry(ProviderRegistryVerb),
}

#[derive(Debug, Subcommand)]
pub enum JourneyVerb {
    /// List all journeys
    List,
    /// Delete a journey
    Remove { id: String },
    /// Create a journey, or a new version of the one with that id
    #[command(after_long_help = JOURNEY_FILE)]
    Publish {
        /// Lowercase letters, digits and hyphens, for example kinal-onboarding
        id: String,
        /// The journey.json file; its captures are relative to its folder
        file: PathBuf,
    },
    /// Read the open comments of a journey
    Comments {
        id: String,
        /// Show the resolved ones too
        #[arg(long)]
        all: bool,
    },
    /// Answer a comment; the owner sees it below the comment
    Reply {
        id: String,
        /// The id of the comment (mh journey comments shows it)
        comment: String,
        text: String,
    },
    /// Close a comment that needs nothing more
    Resolve {
        id: String,
        /// The id of the comment (mh journey comments shows it)
        comment: String,
    },
    /// Reopen a resolved comment
    Reopen {
        id: String,
        #[arg(long)]
        comment: String,
    },
    /// Send pending draft comments of a journey
    SendComments { id: String },
}

const JOURNEY_FILE: &str = r#"The file lists the screens in order and the PNG captures of each one:

{
  "title": "Onboarding web",
  "platform": "desktop-web",
  "nodes": [
    { "id": "account", "title": "Account", "subtitle": "Step 1", "screen": "account" },
    { "id": "team", "title": "Team", "screen": "team" }
  ],
  "branches": [{ "nodes": [{ "id": "error", "title": "Wrong email", "screen": "error" }] }],
  "screens": {
    "account": { "dark": "shots/account-dark.png", "light": "shots/account-light.png" },
    "team": { "dark": "shots/team.png" },
    "error": { "dark": "shots/error.png" }
  }
}

platform is desktop-web or mobile. Each screen needs a dark or a light capture. status is optional:
published, review or changes. Only the owner approves a journey."#;

#[derive(Debug, Args)]
pub struct GateArgs {
    pub title: String,
    /// What is approved
    #[arg(long, default_value = "")]
    pub summary: String,
    /// A fact to decide with; repeat it for more
    #[arg(long)]
    pub fact: Vec<String>,
    /// A fact that needs attention; repeat it for more
    #[arg(long)]
    pub warn: Vec<String>,
    /// A file for the diff; without any, all of them
    #[arg(long)]
    pub path: Vec<String>,
}

#[derive(Debug, Args)]
pub struct EvidenceArgs {
    pub title: String,
    /// What changed
    #[arg(long, default_value = "")]
    pub summary: String,
    #[arg(long)]
    pub before: Option<PathBuf>,
    #[arg(long, default_value = "")]
    pub before_label: String,
    #[arg(long, default_value = "")]
    pub before_caption: String,
    #[arg(long)]
    pub after: PathBuf,
    #[arg(long, default_value = "")]
    pub after_label: String,
    #[arg(long, default_value = "")]
    pub after_caption: String,
    /// A check that was done; repeat it for more
    #[arg(long)]
    pub note: Vec<String>,
}

#[derive(Debug, Subcommand)]
pub enum SessionVerb {
    /// List live provider session sidecars
    List,
    /// Stop one live session sidecar by key, or all with --all
    Stop {
        /// Session key (for example 'chief' or an agent id)
        #[arg(required_unless_present = "all", conflicts_with = "all")]
        key: Option<String>,
        /// Stop all live session sidecars
        #[arg(long)]
        all: bool,
    },
}

#[derive(Debug, Subcommand)]
pub enum DaemonVerb {
    /// Inspect local or remote daemon mode, reachability, and LaunchAgent status
    Status,
    /// Install or update the local macOS LaunchAgent and owner token
    Install,
    /// Ensure the local daemon is started and reachable
    Start,
    /// Stop the local LaunchAgent daemon
    Stop,
    /// Gracefully restart the daemon while preserving running agents
    Restart,
}

#[derive(Debug, Subcommand)]
pub enum MediaVerb {
    /// List attachments, file:// media references, and remote markdown images across chat streams
    List {
        /// Optional filter: 'chief', 'group:<id>', or 'agent:<id>'
        #[arg(long)]
        chat: Option<String>,
    },
    /// Inspect media type, MIME validation, size, and preview support for a local path
    Inspect {
        /// Absolute file path (or file:// URL) to inspect via the daemon
        path: String,
    },
}

#[derive(Debug, Subcommand)]
pub enum PushVerb {
    /// Inspect push relay availability, registered devices, and gate notification state
    Status,
}
