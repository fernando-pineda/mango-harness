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
    }
}

pub fn demo() -> State {
    State {
        messages: vec![
            message(
                0,
                Role::Owner,
                "Lanza en paralelo el checkout de Medstone en 390px, el webhook idempotente de Aspire y la migración RLS de Shield.",
                &[],
            ),
            message(
                1,
                Role::Chief,
                "Van en marcha, cada uno en su worktree. Lo que produzcan queda en Deployed agents; aquí seguimos hablando de lo que quieras.",
                &["tito", "brisa", "nori"],
            ),
            message(
                2,
                Role::Owner,
                "Suma build Android de Kinal, índices de Medstone, socket de Mango, empty state de Shield UI, DKIM de Aspire, widget iOS y onboarding web.",
                &[],
            ),
            message(
                3,
                Role::Chief,
                "Listo, ya son diez. No te interrumpo con detalles.",
                &["milo", "sora", "paco", "kira", "beto", "luma", "nico"],
            ),
            message(
                4,
                Role::Owner,
                "Bien. Ahora ayúdame con el onboarding de Kinal para el lunes.",
                &[],
            ),
            message(
                5,
                Role::Chief,
                "Yo quitaría el paso de empresa: pide solo correo o Google y deja el nombre del espacio para después. La primera sesión debería terminar en una acción real, crear su primera rutina, en menos de dos minutos. Si quieres, lo aterrizo en tres pantallas.",
                &[],
            ),
        ],
        chief_busy: false,
    }
}
