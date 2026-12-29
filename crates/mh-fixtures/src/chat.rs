use mh_i18n::{Lang, Text};
use mh_protocol::chat::{Message, Role, State};

use crate::NOW_MS;

const FIRST_AT: i64 = NOW_MS - 4 * 60_000;

fn message(index: i64, role: Role, text: &str, routed: &[&str]) -> Message {
    Message {
        id: format!("m{}", index + 1),
        role,
        text: text.into(),
        at: FIRST_AT + index * 20_000,
        routed: routed.iter().map(|id| (*id).into()).collect(),
        reply_to: None,
        audio: None,
        error: None,
        attachments: Vec::new(),
    }
}

pub fn demo(lang: Lang) -> State {
    let say = |en, es| Text::new(en, es).get(lang);
    State {
        messages: vec![
            message(
                0,
                Role::Owner,
                say(
                    "Launch the Medstone checkout at 390px, the idempotent webhook for Aspire and the RLS migration for Shield in parallel.",
                    "Lanza en paralelo el checkout de Medstone en 390px, el webhook idempotente de Aspire y la migración RLS de Shield.",
                ),
                &[],
            ),
            message(
                1,
                Role::Chief,
                say(
                    "They are under way, each in its own worktree. What they produce stays in Deployed agents; here we can keep talking about anything you want.",
                    "Van en marcha, cada uno en su worktree. Lo que produzcan queda en Deployed agents; aquí seguimos hablando de lo que quieras.",
                ),
                &["tito", "brisa", "nori"],
            ),
            message(
                2,
                Role::Owner,
                say(
                    "Add the Kinal Android build, the Medstone indexes, the Mango socket, the Shield UI empty state, DKIM for Aspire, the iOS widget and the web onboarding.",
                    "Suma build Android de Kinal, índices de Medstone, socket de Mango, empty state de Shield UI, DKIM de Aspire, widget iOS y onboarding web.",
                ),
                &[],
            ),
            message(
                3,
                Role::Chief,
                say(
                    "Done, that makes ten. I won't interrupt you with details.",
                    "Listo, ya son diez. No te interrumpo con detalles.",
                ),
                &["milo", "sora", "paco", "kira", "beto", "luma", "nico"],
            ),
            message(
                4,
                Role::Owner,
                say(
                    "Good. Now help me with the Kinal onboarding for Monday.",
                    "Bien. Ahora ayúdame con el onboarding de Kinal para el lunes.",
                ),
                &[],
            ),
            message(
                5,
                Role::Chief,
                say(
                    "I would drop the company step: ask only for email or Google and leave the workspace name for later. The first session should end in a real action, creating their first routine, in under two minutes. If you want, I can turn it into three screens.",
                    "Yo quitaría el paso de empresa: pide solo correo o Google y deja el nombre del espacio para después. La primera sesión debería terminar en una acción real, crear su primera rutina, en menos de dos minutos. Si quieres, lo aterrizo en tres pantallas.",
                ),
                &[],
            ),
        ],
        chief_busy: false,
        chief_activity: None,
        chief_subagents: Vec::new(),
        total_messages: 0,
        has_more_messages: false,
    }
}
