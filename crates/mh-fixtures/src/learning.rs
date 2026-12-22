use mh_i18n::{Lang, Text};
use mh_protocol::learning::{Category, Entry, EntryStatus, State, Store};

use crate::NOW_MS;

const MINUTE_MS: i64 = 60_000;

struct Lesson {
    folder: &'static str,
    agent: &'static str,
    minutes_ago: i64,
    status: EntryStatus,
    category: Category,
    memory: Text,
    wiki: Text,
}

const LESSONS: [Lesson; 3] = [
    Lesson {
        folder: "medstone-web",
        agent: "tito",
        minutes_ago: 1,
        status: EntryStatus::Saved,
        category: Category::AvoidedMistake,
        memory: Text::new(
            "Avoid horizontal overflow in the mobile CTA at 390px",
            "Evitar overflow horizontal en CTA móvil a 390px",
        ),
        wiki: Text::new(
            "Mobile checkout at 390px: avoid horizontal overflow of the CTA",
            "Checkout móvil 390px: evitar overflow horizontal del CTA",
        ),
    },
    Lesson {
        folder: "aspire-api",
        agent: "brisa",
        minutes_ago: 3,
        status: EntryStatus::Saved,
        category: Category::AvoidedMistake,
        memory: Text::new(
            "Use onConflictDoNothing for repeated webhooks",
            "Usar onConflictDoNothing en webhooks repetidos",
        ),
        wiki: Text::new(
            "Idempotent webhooks with onConflictDoNothing",
            "Webhooks idempotentes con onConflictDoNothing",
        ),
    },
    Lesson {
        folder: "shield",
        agent: "nori",
        minutes_ago: 4,
        status: EntryStatus::Reviewing,
        category: Category::Lesson,
        memory: Text::new(
            "Add a DELETE policy for admin in RLS",
            "Agregar política DELETE para admin en RLS",
        ),
        wiki: Text::new(
            "RLS migrations: DELETE policy for admin",
            "Migraciones RLS: política DELETE para admin",
        ),
    },
];

fn entry(lang: Lang, lesson: &Lesson, store: Store) -> Entry {
    let (prefix, category, text) = match store {
        Store::Memorias => ("mem", lesson.category, lesson.memory),
        Store::Wiki => ("wiki", Category::Lesson, lesson.wiki),
    };
    Entry {
        id: format!("{prefix}-{}", lesson.folder),
        store,
        folder: lesson.folder.into(),
        category,
        text: text.get(lang).into(),
        agent: Some(lesson.agent.into()),
        at: NOW_MS - lesson.minutes_ago * MINUTE_MS,
        status: lesson.status,
    }
}

pub fn demo(lang: Lang) -> State {
    State {
        active_tasks: Vec::new(),
        provider: "google".into(),
        model: "gemini-3-flash".into(),
        entries: [Store::Memorias, Store::Wiki]
            .into_iter()
            .flat_map(|store| LESSONS.iter().map(move |lesson| entry(lang, lesson, store)))
            .collect(),
    }
}
