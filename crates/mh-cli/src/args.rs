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
    Status,
    /// Deploy an agent in a folder
    Dispatch {
        /// The folder, for example '#kinal-web'
        folder: String,
        /// The whole task for the agent
        task: String,
        /// The provider that runs the task
        #[arg(long)]
        provider: Option<String>,
    },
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
    /// Take a finished agent off the panel
    Dismiss { agent: String },
    /// Publish screen captures for the owner to review
    #[command(subcommand)]
    Journey(JourneyVerb),
    /// Read the memories of a folder
    Memories { folder: String },
    /// Read the wiki of a folder
    Wiki { folder: String },
}

#[derive(Debug, Subcommand)]
pub enum JourneyVerb {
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
