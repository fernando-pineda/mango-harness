use std::path::PathBuf;

use clap::{Args, Parser, Subcommand};

#[derive(Debug, Parser)]
#[command(
    name = "mh",
    version,
    about = "Despacha y reporta trabajo en Mango Harness"
)]
pub struct Cli {
    #[command(subcommand)]
    pub verb: Verb,
}

#[derive(Debug, Subcommand)]
pub enum Verb {
    /// Lista las carpetas de proyecto
    Projects,
    /// Lista los agentes y lo que hace cada uno
    Status,
    /// Despliega un agente en una carpeta
    Dispatch {
        /// Carpeta, por ejemplo '#kinal-web'
        folder: String,
        /// Tarea completa para el agente
        task: String,
        /// Proveedor que ejecuta la tarea
        #[arg(long)]
        provider: Option<String>,
    },
    /// Reporta el avance del agente actual
    Report {
        /// Estado en pocas palabras
        text: Option<String>,
        /// Avance de 0 a 100
        #[arg(long)]
        progress: Option<u8>,
    },
    /// Pide la aprobación del owner con el diff del worktree
    Gate(GateArgs),
    /// Muestra el pull request de la rama actual en el panel
    Pr,
    /// Muestra la evidencia visual en el panel
    Evidence(EvidenceArgs),
    /// Aprueba el gate abierto o el pull request de un agente
    Approve {
        agent: String,
        /// Id del gate que vio el owner (sale en mh status)
        #[arg(long)]
        gate: Option<String>,
    },
    /// Devuelve una nota al agente
    Changes {
        agent: String,
        note: String,
        /// Id del gate que vio el owner (sale en mh status)
        #[arg(long)]
        gate: Option<String>,
    },
    /// Detiene un agente
    Stop { agent: String },
    /// Quita del panel un agente terminado
    Dismiss { agent: String },
    /// Publish screen captures for the owner to review
    #[command(subcommand)]
    Journey(JourneyVerb),
    /// Lee las memorias de una carpeta
    Memorias { folder: String },
    /// Lee la wiki de una carpeta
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
    /// Qué se aprueba
    #[arg(long, default_value = "")]
    pub summary: String,
    /// Dato para decidir; se puede repetir
    #[arg(long)]
    pub fact: Vec<String>,
    /// Dato que pide atención; se puede repetir
    #[arg(long)]
    pub warn: Vec<String>,
    /// Archivo que entra en el diff; sin ninguno entran todos
    #[arg(long)]
    pub path: Vec<String>,
}

#[derive(Debug, Args)]
pub struct EvidenceArgs {
    pub title: String,
    /// Qué cambió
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
    /// Comprobación hecha; se puede repetir
    #[arg(long)]
    pub note: Vec<String>,
}
