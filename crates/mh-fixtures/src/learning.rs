use mh_protocol::learning::{Entry, EntryStatus, State, Store};

use crate::NOW_MS;

const MINUTE_MS: i64 = 60_000;

struct Lesson {
    folder: &'static str,
    agent: &'static str,
    minutes_ago: i64,
    status: EntryStatus,
    category: &'static str,
    memory: &'static str,
    wiki: &'static str,
}

const LESSONS: [Lesson; 3] = [
    Lesson {
        folder: "medstone-web",
        agent: "tito",
        minutes_ago: 1,
        status: EntryStatus::Saved,
        category: "Error evitado",
        memory: "Evitar overflow horizontal en CTA móvil a 390px",
        wiki: "Checkout móvil 390px: evitar overflow horizontal del CTA",
    },
    Lesson {
        folder: "aspire-api",
        agent: "brisa",
        minutes_ago: 3,
        status: EntryStatus::Saved,
        category: "Error evitado",
        memory: "Usar onConflictDoNothing en webhooks repetidos",
        wiki: "Webhooks idempotentes con onConflictDoNothing",
    },
    Lesson {
        folder: "shield",
        agent: "nori",
        minutes_ago: 4,
        status: EntryStatus::Reviewing,
        category: "Lección",
        memory: "Agregar política DELETE para admin en RLS",
        wiki: "Migraciones RLS: política DELETE para admin",
    },
];

fn entry(lesson: &Lesson, store: Store) -> Entry {
    let (prefix, category, text) = match store {
        Store::Memorias => ("mem", lesson.category, lesson.memory),
        Store::Wiki => ("wiki", "Lección", lesson.wiki),
    };
    Entry {
        id: format!("{prefix}-{}", lesson.folder),
        store,
        folder: lesson.folder.into(),
        category: category.into(),
        text: text.into(),
        agent: Some(lesson.agent.into()),
        at: NOW_MS - lesson.minutes_ago * MINUTE_MS,
        status: lesson.status,
    }
}

pub fn demo() -> State {
    State {
        active_tasks: Vec::new(),
        provider: "google".into(),
        model: "gemini-3-flash".into(),
        entries: [Store::Memorias, Store::Wiki]
            .into_iter()
            .flat_map(|store| LESSONS.iter().map(move |lesson| entry(lesson, store)))
            .collect(),
    }
}
