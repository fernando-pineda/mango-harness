use mh_i18n::Lang::{self, En, Es};
use mh_i18n::Text;

use crate::error::{Early, ProviderError, Refusal};

pub const STOPPED: Text = Text::new("Stopped", "Detenido");
pub const CUT_ANSWER: Text = Text::new(
    "_This answer was cut here, at 20,000 characters._",
    "_Esta respuesta se cortó aquí, a los 20,000 caracteres._",
);
pub const COMPACTED: Text = Text::new("I compacted the conversation.", "Compacté la conversación.");
pub const INTERRUPTED: Text = Text::new("Interrupted", "Interrumpido");
pub const PROVIDER_FAILED: Text = Text::new(
    "the provider returned an error",
    "el proveedor devolvió un error",
);

pub fn refusal(refusal: &Refusal) -> Text {
    match refusal {
        Refusal::NoAgent => Text::new("that agent no longer exists", "ese agente ya no existe"),
        Refusal::NoBot => Text::new("that bot no longer exists", "ese bot ya no existe"),
        Refusal::EmptyBotName => Text::new("the bot name is empty", "falta el nombre del bot"),
        Refusal::BotPaused => Text::new("that bot is paused", "ese bot está pausado"),
        Refusal::NoTask => Text::new(
            "that scheduled task no longer exists",
            "esa tarea programada ya no existe",
        ),
        Refusal::EmptyTaskName => {
            Text::new("the task name is empty", "falta el nombre de la tarea")
        }
        Refusal::InvalidMonthlyDays => Text::new(
            "monthly task days must be between 1 and 31",
            "los días de una tarea mensual deben estar entre 1 y 31",
        ),
        Refusal::InvalidWeekday => Text::new(
            "weekday indices must be between 0 and 6",
            "los días de la semana deben estar entre 0 y 6",
        ),
        Refusal::EmptyMemory => Text::new(
            "the memory text is empty",
            "el texto del recuerdo está vacío",
        ),
        Refusal::NoGroup => Text::new("that group does not exist", "ese grupo no existe"),
        Refusal::NotBotGroup => Text::new(
            "that group is not a bot group",
            "ese grupo no es un grupo de bots",
        ),
        Refusal::CrossSectionReorder => Text::new(
            "pinned and unpinned items cannot be reordered across sections",
            "los elementos fijados y no fijados no pueden reordenarse entre secciones",
        ),
        Refusal::EmptyGroupName => {
            Text::new("the group name is empty", "falta el nombre del grupo")
        }
        Refusal::ChiefNotMember => Text::new(
            "the Group Chief has to be a member of the group",
            "el Group Chief tiene que ser miembro del grupo",
        ),
        Refusal::NotGroupChief => Text::new(
            "only the Group Chief can message the members of its group",
            "solo el Group Chief puede escribir a los miembros de su grupo",
        ),
        Refusal::NoFolder => Text::new(
            "that project folder does not exist",
            "esa carpeta de proyecto no existe",
        ),
        Refusal::FolderWithAt => Text::new(
            "a project folder is written with #, never with @",
            "una carpeta de proyecto se escribe con #, nunca con @",
        ),
        Refusal::NoMessage => {
            Text::new("that message no longer exists", "ese mensaje ya no existe")
        }
        Refusal::NoQuestion => Text::new(
            "that reply has no message of yours before it",
            "esa respuesta no tiene un mensaje tuyo antes",
        ),
        Refusal::NotEditable => Text::new(
            "only a message of yours can be edited, and it needs text",
            "solo se edita un mensaje tuyo y con texto",
        ),
        Refusal::EmptyMessage => Text::new("the message is empty", "el mensaje está vacío"),
        Refusal::EmptyTask => Text::new("the task is empty", "la tarea está vacía"),
        Refusal::EmptyNote => Text::new("the note is empty", "la nota está vacía"),
        Refusal::EmptyFile => Text::new("the file is empty", "el archivo está vacío"),
        Refusal::LargeFile => Text::new(
            "the file is larger than 256 MB",
            "el archivo pesa más de 256 MB",
        ),
        Refusal::NoAttachment => Text::new(
            "an attached file is not on the daemon's computer; attach it again",
            "un archivo adjunto no está en el equipo del daemon; adjúntalo otra vez",
        ),
        Refusal::BadVoice => Text::new(
            "the voice note could not be read; record it again",
            "la nota de voz no se pudo leer; grábala otra vez",
        ),
        Refusal::OnlyOwnerWrites => Text::new(
            "only the owner writes in the chat",
            "solo el owner escribe en el chat",
        ),
        Refusal::OlderGate => Text::new(
            "that decision is not for the gate that is open now",
            "esa decisión no es para el gate que está abierto ahora",
        ),
        Refusal::OpenGate => Text::new(
            "that agent is waiting for a decision on its gate",
            "ese agente espera una decisión sobre su gate",
        ),
        Refusal::ClosedGate => {
            Text::new("that gate is no longer open", "ese gate ya no está abierto")
        }
        Refusal::NothingToReview => Text::new(
            "that agent has nothing to review",
            "ese agente no tiene nada por revisar",
        ),
        Refusal::OwnerSilent => Text::new(
            "the owner has not written since this was ready for review; ask them and wait for their answer",
            "el owner no ha escrito desde que esto quedó listo para revisar; pregúntale y espera su respuesta",
        ),
        Refusal::Ended => Text::new("that agent already finished", "ese agente ya terminó"),
        Refusal::AgentStopped => Text::new("that agent is stopped", "ese agente está detenido"),
        Refusal::Nested => Text::new(
            "that agent works inside another one",
            "ese agente trabaja dentro de otro",
        ),
        Refusal::NoSubagentDispatch => Text::new(
            "deployed agents cannot dispatch subagents; run subagents natively inside the same session",
            "los agentes desplegados no pueden lanzar subagentes; usa subagentes nativos dentro de la misma sesión",
        ),
        Refusal::NoChanges => Text::new(
            "those files have no changes; make the change in your worktree and open the gate again",
            "esos archivos no tienen cambios; haz el cambio en tu worktree y abre el gate de nuevo",
        ),
        Refusal::NoDiff => Text::new(
            "those files could not be compared; give paths inside your worktree",
            "esos archivos no se pudieron comparar; da rutas dentro de tu worktree",
        ),
        Refusal::NoPullRequest => Text::new(
            "the branch of this worktree has no pull request",
            "la rama de este worktree no tiene un pull request",
        ),
        Refusal::NoWorktree => Text::new(
            "that agent has no worktree yet",
            "ese agente aún no tiene worktree",
        ),
        Refusal::NoCapture => Text::new(
            "that capture could not be read",
            "esa captura no se pudo leer",
        ),
        Refusal::BadCapture => Text::new(
            "that capture is not a PNG, JPEG or WebP image",
            "esa captura no es una imagen PNG, JPEG o WebP",
        ),
        Refusal::NoJourney => {
            Text::new("that journey no longer exists", "ese journey ya no existe")
        }
        Refusal::NoPendingComments => Text::new(
            "there are no pending comments to send",
            "no hay comentarios pendientes por enviar",
        ),
        Refusal::Failed | Refusal::Provider(_) => Text::new(
            "something failed in the daemon; check its log",
            "algo falló en el daemon; revisa su registro",
        ),
    }
}

pub fn provider(error: &ProviderError, lang: Lang) -> String {
    let fixed = match (error, lang) {
        (ProviderError::Refused { message, .. }, _) if message.is_empty() => PROVIDER_FAILED,
        (ProviderError::Off(label), En) => {
            return format!("{label} stays off: its CLI cannot take the Slack safety rules yet");
        }
        (ProviderError::Off(label), Es) => {
            return format!(
                "{label} sigue apagado: su CLI aún no acepta las reglas de seguridad de Slack"
            );
        }
        (ProviderError::Disabled(label), En) => {
            return format!("{label} is turned off in Settings");
        }
        (ProviderError::Disabled(label), Es) => {
            return format!("{label} está desactivado en Settings");
        }
        (ProviderError::OpenQuote(label), En) => {
            return format!("the command of {label} has an open quote");
        }
        (ProviderError::OpenQuote(label), Es) => {
            return format!("el comando de {label} tiene una comilla sin cerrar");
        }
        (ProviderError::NotInstalled(label), En) => {
            return format!("the CLI of {label} is not installed");
        }
        (ProviderError::NotInstalled(label), Es) => {
            return format!("la CLI de {label} no está instalada");
        }
        (ProviderError::CustomCommand(label), En) => {
            return format!(
                "{label} only starts with its default command, because of the Slack safety rules"
            );
        }
        (ProviderError::CustomCommand(label), Es) => {
            return format!(
                "{label} solo inicia con su comando original, por las reglas de seguridad de Slack"
            );
        }
        (
            ProviderError::OldCli {
                label,
                reported,
                needed,
            },
            En,
        ) => {
            return format!(
                "the CLI of {label} is version {reported}, and the Slack safety rules need {needed} or newer"
            );
        }
        (
            ProviderError::OldCli {
                label,
                reported,
                needed,
            },
            Es,
        ) => {
            return format!(
                "la CLI de {label} es la versión {reported}, y las reglas de seguridad de Slack piden la {needed} o una más nueva"
            );
        }
        (ProviderError::Spawn(label), En) => return format!("{label} could not be started"),
        (ProviderError::Spawn(label), Es) => return format!("no se pudo iniciar {label}"),
        (ProviderError::SlowToOpen(label), En) => {
            return format!(
                "{label} did not open the session in time; check that its CLI is signed in"
            );
        }
        (ProviderError::SlowToOpen(label), Es) => {
            return format!(
                "{label} no abrió la sesión a tiempo; revisa que su CLI tenga la sesión iniciada"
            );
        }
        (ProviderError::NoModels(label), En) => {
            return format!(
                "the CLI of {label} offers no models of its own; add its key in that CLI"
            );
        }
        (ProviderError::NoModels(label), Es) => {
            return format!(
                "la CLI de {label} no ofrece modelos suyos; agrega su clave en esa CLI"
            );
        }
        (ProviderError::Refused { message, .. }, En) => {
            return format!("the provider refused the request: {message}");
        }
        (ProviderError::Refused { message, .. }, Es) => {
            return format!("el proveedor rechazó la petición: {message}");
        }
        (ProviderError::Rejected(tool), En) => {
            return format!("the turn ended when the Slack safety rules rejected {tool}");
        }
        (ProviderError::Rejected(tool), Es) => {
            return format!(
                "el turno terminó cuando las reglas de seguridad de Slack rechazaron {tool}"
            );
        }
        (ProviderError::Unknown, _) => {
            Text::new("that provider does not exist", "ese proveedor no existe")
        }
        (ProviderError::LiftedRules, _) => Text::new(
            "a policy in the OpenCode configuration lifts the Slack safety rules",
            "una política de la configuración de OpenCode anula las reglas de seguridad de Slack",
        ),
        (ProviderError::NoRules, _) => Text::new(
            "the Slack safety rules cannot be applied; check the daemon's log",
            "no se pueden aplicar las reglas de seguridad de Slack; revisa el registro del daemon",
        ),
        (ProviderError::NoToken, _) => Text::new(
            "the session got no token of its own; restart the daemon",
            "la sesión no recibió su propio token; reinicia el daemon",
        ),
        (ProviderError::SignIn, _) => Text::new(
            "the provider asks you to sign in with its own CLI",
            "el proveedor pide iniciar sesión en su propia CLI",
        ),
        (ProviderError::Stopped, _) => Text::new(
            "the provider stopped before it finished",
            "el proveedor se detuvo antes de terminar",
        ),
        (ProviderError::EndedEarly(Early::Silent), _) => Text::new(
            "the provider stopped answering",
            "el proveedor dejó de responder",
        ),
        (ProviderError::EndedEarly(Early::Background), _) => Text::new(
            "the work left in the background never ended",
            "el trabajo que quedó en segundo plano nunca terminó",
        ),
        (ProviderError::EndedEarly(Early::Refused), _) => Text::new(
            "the model chose not to continue",
            "el modelo no quiso continuar",
        ),
        (ProviderError::EndedEarly(Early::Requests), _) => Text::new(
            "the provider reached the request limit of one turn",
            "el proveedor llegó al límite de peticiones de un turno",
        ),
        (ProviderError::EndedEarly(Early::Cancelled), _) => Text::new(
            "the provider cancelled the turn on its own",
            "el proveedor canceló el turno por su cuenta",
        ),
        (ProviderError::NoAnswer, _) => Text::new(
            "the provider returned no answer",
            "el proveedor no devolvió respuesta",
        ),
        (ProviderError::NotSaved, _) => Text::new(
            "the session could not be saved; check the daemon's log",
            "no se pudo guardar la sesión; revisa el registro del daemon",
        ),
        (ProviderError::NoSkill, _) => Text::new(
            "the skill file could not be read",
            "no se pudo leer el archivo de la skill",
        ),
        (ProviderError::NoRepository, _) => Text::new(
            "the project folder is not a Git repository",
            "la carpeta del proyecto no es un repositorio Git",
        ),
        (ProviderError::NoWorktree, _) => Text::new(
            "the agent's worktree could not be prepared; check the daemon's log",
            "no se pudo preparar el worktree del agente; revisa el registro del daemon",
        ),
        (ProviderError::NoMessage, _) => {
            Text::new("that message no longer exists", "ese mensaje ya no existe")
        }
        (ProviderError::NoTranscript, _) => Text::new(
            "the voice note has no transcript; record it again",
            "la nota de voz no tiene transcripción; grábala otra vez",
        ),
        (ProviderError::UnclearVoice, _) => Text::new(
            "the voice note was not understood",
            "no se entendió la nota de voz",
        ),
        (ProviderError::LongVoice, _) => Text::new(
            "the voice note took too long to transcribe",
            "la nota de voz tardó demasiado en transcribirse",
        ),
        (ProviderError::NoListener, _) => Text::new(
            "no provider that is on can hear a voice note; turn on Google in Settings, Providers, and sign in with its CLI",
            "ningún proveedor activo puede escuchar una nota de voz; activa Google en Settings, Proveedores, e inicia sesión con su CLI",
        ),
    };
    fixed.get(lang).to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    const LABEL: &str = "Google";

    fn provider_errors() -> Vec<ProviderError> {
        let early = [
            Early::Silent,
            Early::Background,
            Early::Refused,
            Early::Requests,
            Early::Cancelled,
        ];
        let mut errors = early.map(ProviderError::EndedEarly).to_vec();
        errors.extend([
            ProviderError::Unknown,
            ProviderError::Off(LABEL),
            ProviderError::Disabled(LABEL),
            ProviderError::OpenQuote(LABEL),
            ProviderError::NotInstalled(LABEL),
            ProviderError::CustomCommand(LABEL),
            ProviderError::OldCli {
                label: LABEL,
                reported: "1.0.0".to_owned(),
                needed: "1.6.1".to_owned(),
            },
            ProviderError::LiftedRules,
            ProviderError::NoRules,
            ProviderError::NoToken,
            ProviderError::Spawn(LABEL),
            ProviderError::SlowToOpen(LABEL),
            ProviderError::NoModels(LABEL),
            ProviderError::SignIn,
            ProviderError::Stopped,
            ProviderError::Refused {
                code: 1,
                message: "quota".to_owned(),
            },
            ProviderError::Rejected("slack_send_message".to_owned()),
            ProviderError::NoAnswer,
            ProviderError::NotSaved,
            ProviderError::NoSkill,
            ProviderError::NoRepository,
            ProviderError::NoWorktree,
            ProviderError::NoMessage,
            ProviderError::NoTranscript,
            ProviderError::UnclearVoice,
            ProviderError::LongVoice,
            ProviderError::NoListener,
        ]);
        errors
    }

    const REFUSALS: [Refusal; 44] = [
        Refusal::NoAgent,
        Refusal::NoBot,
        Refusal::EmptyBotName,
        Refusal::BotPaused,
        Refusal::NoTask,
        Refusal::EmptyTaskName,
        Refusal::InvalidMonthlyDays,
        Refusal::InvalidWeekday,
        Refusal::EmptyMemory,
        Refusal::NoGroup,
        Refusal::NotBotGroup,
        Refusal::CrossSectionReorder,
        Refusal::EmptyGroupName,
        Refusal::ChiefNotMember,
        Refusal::NotGroupChief,
        Refusal::NoFolder,
        Refusal::FolderWithAt,
        Refusal::NoMessage,
        Refusal::NoQuestion,
        Refusal::NotEditable,
        Refusal::EmptyMessage,
        Refusal::EmptyTask,
        Refusal::EmptyNote,
        Refusal::EmptyFile,
        Refusal::LargeFile,
        Refusal::NoAttachment,
        Refusal::BadVoice,
        Refusal::OnlyOwnerWrites,
        Refusal::OlderGate,
        Refusal::OpenGate,
        Refusal::ClosedGate,
        Refusal::NothingToReview,
        Refusal::OwnerSilent,
        Refusal::Ended,
        Refusal::AgentStopped,
        Refusal::Nested,
        Refusal::NoSubagentDispatch,
        Refusal::NoChanges,
        Refusal::NoDiff,
        Refusal::NoPullRequest,
        Refusal::NoWorktree,
        Refusal::NoCapture,
        Refusal::BadCapture,
        Refusal::NoJourney,
        Refusal::NoPendingComments,
        Refusal::Failed,
    ];

    #[test]
    fn every_reason_is_a_sentence_in_both_languages() {
        let provider = provider_errors().into_iter().map(Refusal::Provider);
        for reason in REFUSALS.into_iter().chain(provider) {
            let [en, es] = Lang::ALL.map(|lang| reason.clone().into_error(lang).to_string());
            assert_ne!(en, es);
            for text in [en, es] {
                let lower = text.starts_with(LABEL) || text.starts_with(char::is_lowercase);
                assert!(lower && !text.ends_with('.'), "{text}");
            }
        }
    }
}
