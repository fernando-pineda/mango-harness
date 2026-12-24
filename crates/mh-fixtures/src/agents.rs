use mh_protocol::UnixMs;
use mh_protocol::agents::{
    Agent, AgentAvatar, AgentMessage, AgentMessageSender, DiffLine, FileDiff, Gate, GateFact,
    Group, GroupMessage, GroupSender, Inspector, LineKind, PullRequest, Shot, State, Status,
    VisualEvidence,
};
use mh_protocol::chat::{ActivityKind, ChiefActivity};

use crate::NOW_MS;

const CHECKOUT_ANSWER: &str = "El botón ya queda dentro de la pantalla a **390 px**.\n\n\
    - `checkout.css`: el contenedor deja de tener ancho fijo.\n\
    - `Checkout.tsx`: el botón ocupa todo el ancho en móvil.\n\n\
    Pasaron las 14 pruebas. ¿Quieres que haga lo mismo en el carrito?";
const SOCKET_ANSWER: &str = "## Socket de recarga en vivo\n\n\
    El socket se cerraba al suspender el equipo y nadie lo abría otra vez.\n\n\
    | Caso | Antes | Ahora |\n\
    |---|---|---|\n\
    | Suspender y volver | Sin recarga | Vuelve en 1 s |\n\
    | Servidor reiniciado | Sin recarga | Vuelve en 2 s |\n\n\
    ```sh\nnpm test -- socket\n```\n\n\
    Encontré algo más: `GET /../server.js` devuelve archivos fuera de `public/`. No lo toqué.";

pub fn demo() -> State {
    State {
        agents: vec![
            Agent {
                task: "Fix checkout button on 390px".into(),
                output: "PR #482 · img".into(),
                answer: CHECKOUT_ANSWER.into(),
                inspector: Some(Inspector::Visual(Box::new(checkout_evidence()))),
                ..done("tito", "Tito", "#8ecda3", "medstone-web", "google", 41)
            },
            Agent {
                task: "Idempotent webhook retry".into(),
                output: "PR #219".into(),
                answer: "El reintento ya es idempotente. Está en el **PR #219**.".into(),
                approved: true,
                inspector: Some(Inspector::Pr(webhook_pr())),
                ..done("brisa", "Brisa", "#f2a18f", "aspire-api", "anthropic", 72)
            },
            Agent {
                task: "RLS migration policies".into(),
                status: Status::Gate,
                output: "SQL review".into(),
                inspector: Some(Inspector::Gate(rls_gate())),
                ..agent("nori", "Nori", "#78c4bc", "shield", "openai", 165)
            },
            Agent {
                task: "Android release build".into(),
                progress: Some(78),
                output: "78%".into(),
                activity: Some(ChiefActivity {
                    kind: ActivityKind::Running,
                    target: Some("gradle assembleRelease".into()),
                }),
                messages: vec![
                    AgentMessage {
                        id: "milo-1".into(),
                        sender: AgentMessageSender::Chief,
                        text: "Build the signed Android release bundle and check APK signatures.".into(),
                        at: seconds_ago(198),
                        attachments: Vec::new(),
                        error: None,
                    },
                    AgentMessage {
                        id: "milo-2".into(),
                        sender: AgentMessageSender::Agent,
                        text: "Compiling release bundle in worktree. Duna is verifying Gradle outputs and Rolo checked the APK signature.".into(),
                        at: seconds_ago(90),
                        attachments: Vec::new(),
                        error: None,
                    },
                ],
                inspector: note(
                    "Milo está compilando el bundle de release de Android en su worktree. El avance y la salida quedan fuera de la conversación.",
                ),
                ..agent("milo", "Milo", "#86c6e8", "kinal-app", "google", 198)
            },
            Agent {
                task: "Gradle bundle check".into(),
                parent: Some("milo".into()),
                ..agent("duna", "Duna", "#f0c97a", "kinal-app", "google", 74)
            },
            Agent {
                task: "Verify APK signatures".into(),
                parent: Some("milo".into()),
                ..done("rolo", "Rolo", "#9ccfa9", "kinal-app", "google", 42)
            },
            Agent {
                task: "Query index optimization".into(),
                progress: Some(62),
                output: "62%".into(),
                activity: Some(ChiefActivity {
                    kind: ActivityKind::Reading,
                    target: Some("migrations/0014_indexes.sql".into()),
                }),
                inspector: note(
                    "Sora está comparando planes de ejecución para elegir el índice compuesto de la consulta principal.",
                ),
                ..agent("sora", "Sora", "#b4a0e2", "medstone-back", "anthropic", 124)
            },
            Agent {
                task: "EXPLAIN query plans".into(),
                parent: Some("sora".into()),
                ..agent("vera", "Vera", "#c9a6e6", "medstone-back", "anthropic", 58)
            },
            Agent {
                task: "Live reload socket fix".into(),
                output: "PR #304".into(),
                answer: SOCKET_ANSWER.into(),
                inspector: note(
                    "Paco terminó el arreglo del socket de recarga en vivo y lo dejó listo para revisar.",
                ),
                ..done("paco", "Paco", "#f1ae87", "mango", "opencode", 54)
            },
            Agent {
                task: "Audit table empty state".into(),
                output: "img ready".into(),
                inspector: note(
                    "Kira terminó la evidencia visual del estado vacío de la tabla de auditoría.",
                ),
                ..done("kira", "Kira", "#f1a0bb", "shield-ui", "opencode", 89)
            },
            Agent {
                task: "Rotate DKIM selector keys".into(),
                status: Status::Planning,
                output: "plan.md".into(),
                inspector: note(
                    "Beto está armando el plan de rotación antes de tocar los selectores DKIM.",
                ),
                ..agent("beto", "Beto", "#eed38a", "aspire-mail", "openai", 18)
            },
            Agent {
                task: "Daily summary widget".into(),
                output: "PR #307".into(),
                answer: "El widget de resumen diario está en el **PR #307**.".into(),
                inspector: note("Luma terminó el widget de resumen diario y su PR está listo."),
                ..done("luma", "Luma", "#7cd5d7", "mango-ios", "google", 107)
            },
            Agent {
                task: "Simplify onboarding flow".into(),
                progress: Some(34),
                output: "34%".into(),
                activity: Some(ChiefActivity {
                    kind: ActivityKind::Editing,
                    target: Some("Onboarding.tsx".into()),
                }),
                inspector: note(
                    "Nico está simplificando el onboarding de Kinal web en su worktree.",
                ),
                ..agent("nico", "Nico", "#c4dd85", "kinal-web", "opencode", 62)
            },
        ],
        groups: vec![
            Group {
                id: "release-crew".into(),
                name: "Release crew".into(),
                members: vec!["reviewer".into(), "ui-designer".into(), "docs-writer".into()],
                chief: Some("reviewer".into()),
                rules: "Coordinate pre-release reviews, visual evidence checks and merge readiness.".into(),
                project: Some("kinal-web".into()),
                created_at: seconds_ago(3600),
                updated_at: seconds_ago(120),
                messages: vec![
                    GroupMessage {
                        id: "rc-1".into(),
                        sender: GroupSender::Owner,
                        text: "Check the checkout fix, the webhook PR and the RLS migration before I merge.".into(),
                        at: seconds_ago(240),
                        attachments: Vec::new(),
                        error: None,
                    },
                    GroupMessage {
                        id: "rc-2".into(),
                        sender: GroupSender::Agent {
                            id: "reviewer".into(),
                            name: "Reviewer".into(),
                            folder: "review".into(),
                            avatar: AgentAvatar {
                                shape: "shield".into(),
                                color: "menta".into(),
                            },
                        },
                        text: "Checkout fix looks good at 390 px. The CTA stays inside the viewport and all 14 tests pass.".into(),
                        at: seconds_ago(180),
                        attachments: Vec::new(),
                        error: None,
                    },
                    GroupMessage {
                        id: "rc-3".into(),
                        sender: GroupSender::Agent {
                            id: "ui-designer".into(),
                            name: "UI designer".into(),
                            folder: "design".into(),
                            avatar: AgentAvatar {
                                shape: "cloud".into(),
                                color: "rosa".into(),
                            },
                        },
                        text: "Webhook PR #219 is idempotent now. Duplicate events return early and no order is fulfilled twice.".into(),
                        at: seconds_ago(150),
                        attachments: Vec::new(),
                        error: None,
                    },
                    GroupMessage {
                        id: "rc-4".into(),
                        sender: GroupSender::Agent {
                            id: "docs-writer".into(),
                            name: "Docs writer".into(),
                            folder: "docs".into(),
                            avatar: AgentAvatar {
                                shape: "pillow".into(),
                                color: "durazno".into(),
                            },
                        },
                        text: "RLS migration is ready. It adds DELETE policies for admins and blocks cross-workspace reads.".into(),
                        at: seconds_ago(120),
                        attachments: Vec::new(),
                        error: None,
                    },
                ],
            },
            Group {
                id: "mobile-squad".into(),
                name: "Mobile squad".into(),
                members: vec!["test-runner".into(), "ui-designer".into()],
                chief: Some("test-runner".into()),
                rules: "Keep iOS and Android builds green and verify mobile UI parity.".into(),
                project: Some("mango-ios".into()),
                created_at: seconds_ago(7200),
                updated_at: seconds_ago(1080),
                messages: vec![GroupMessage {
                    id: "ms-1".into(),
                    sender: GroupSender::Agent {
                        id: "test-runner".into(),
                        name: "Test runner".into(),
                        folder: "tests".into(),
                        avatar: AgentAvatar {
                            shape: "star".into(),
                            color: "cielo".into(),
                        },
                    },
                    text: "APK signature verified".into(),
                    at: seconds_ago(1080),
                    attachments: Vec::new(),
                    error: None,
                }],
            },
        ],
    }
}

fn agent(id: &str, name: &str, color: &str, folder: &str, provider: &str, seconds: i64) -> Agent {
    Agent {
        id: id.into(),
        name: name.into(),
        folder: folder.into(),
        provider: provider.into(),
        model: None,
        effort: None,
        task: String::new(),
        status: Status::Running,
        started_at: seconds_ago(seconds),
        finished_at: None,
        progress: None,
        output: String::new(),
        answer: String::new(),
        approved: false,
        parent: None,
        avatar: AgentAvatar {
            shape: id.into(),
            color: color.into(),
        },
        inspector: None,
        profile_id: None,
        group: None,
        activity: None,
        plan: Vec::new(),
        archived: false,
        recovered: false,
        messages: Vec::new(),
    }
}

fn done(id: &str, name: &str, color: &str, folder: &str, provider: &str, seconds: i64) -> Agent {
    Agent {
        status: Status::Done,
        finished_at: Some(NOW_MS),
        archived: true,
        ..agent(id, name, color, folder, provider, seconds)
    }
}

fn seconds_ago(seconds: i64) -> UnixMs {
    NOW_MS - seconds * 1000
}

fn note(text: &str) -> Option<Inspector> {
    Some(Inspector::Task { note: text.into() })
}

fn hunk(text: &str) -> DiffLine {
    line(LineKind::Hunk, None, None, text)
}

fn ctx(old: u32, new: u32, text: &str) -> DiffLine {
    line(LineKind::Context, Some(old), Some(new), text)
}

fn add(new: u32, text: &str) -> DiffLine {
    line(LineKind::Add, None, Some(new), text)
}

fn del(old: u32, text: &str) -> DiffLine {
    line(LineKind::Del, Some(old), None, text)
}

fn line(kind: LineKind, old_no: Option<u32>, new_no: Option<u32>, text: &str) -> DiffLine {
    DiffLine {
        kind,
        old_no,
        new_no,
        text: text.into(),
    }
}

fn file(path: &str, additions: u32, deletions: u32, lines: Vec<DiffLine>) -> FileDiff {
    FileDiff {
        path: path.into(),
        additions,
        deletions,
        lines,
    }
}

fn webhook_pr() -> PullRequest {
    PullRequest {
        number: 219,
        title: "Webhook idempotente".into(),
        url: "https://github.com/aspire/aspire-api/pull/219".into(),
        branch: "fix/webhook-idempotency".into(),
        base: "main".into(),
        additions: 84,
        deletions: 31,
        checks_passed: 9,
        checks_total: 9,
        mergeable: Some(true),
        updated_at: seconds_ago(60),
        files: vec![
            file(
                "src/webhooks/handle.ts",
                38,
                19,
                vec![
                    hunk("@@ -43,3 +43,6 @@"),
                    del(
                        43,
                        "  await db.insert(webhookEvents).values({ id: event.id, type: event.type })",
                    ),
                    del(44, "  await fulfill(await findOrder(meta.orderId), event)"),
                    add(43, "  const claimed = await db.insert(webhookEvents)"),
                    add(
                        44,
                        "    .values({ id: event.id, type: event.type }).onConflictDoNothing()",
                    ),
                    add(45, "    .returning({ id: webhookEvents.id })"),
                    add(46, "  if (!claimed.length) return ok({ duplicate: true })"),
                    add(47, "  await fulfill(await findOrder(meta.orderId), event)"),
                    ctx(45, 48, "  return ok({ received: true })"),
                ],
            ),
            file(
                "db/migrations/0007_webhook_events.sql",
                28,
                4,
                vec![
                    hunk("@@ -0,0 +1,6 @@"),
                    add(1, "create table webhook_events ("),
                    add(2, "  id text primary key,"),
                    add(3, "  type text not null,"),
                    add(4, "  received_at timestamptz not null default now()"),
                    add(5, ");"),
                    add(
                        6,
                        "create index webhook_events_received_idx on webhook_events (received_at);",
                    ),
                ],
            ),
            file(
                "tests/webhook.retry.test.ts",
                18,
                8,
                vec![
                    hunk("@@ -18,3 +18,5 @@"),
                    del(18, "  await post(event)"),
                    del(19, "  expect(fulfill).toHaveBeenCalledTimes(2)"),
                    add(18, "  await post(event)"),
                    add(19, "  await post(event)"),
                    add(20, "  expect(fulfill).toHaveBeenCalledTimes(1)"),
                    add(
                        21,
                        "  expect(res.body).toEqual({ ok: true, duplicate: true })",
                    ),
                    ctx(20, 22, "})"),
                ],
            ),
        ],
    }
}

fn checkout_evidence() -> VisualEvidence {
    VisualEvidence {
        title: "Checkout móvil a 390px".into(),
        summary: "El CTA y el total quedan dentro de la rejilla en el viewport de 390px.".into(),
        before: Some(Shot {
            label: "offset 32px".into(),
            caption: "El CTA se sale del viewport y el total queda desalineado.".into(),
            path: "demo:checkout-before".into(),
            width: 390,
            height: 844,
        }),
        after: Shot {
            label: "0px".into(),
            caption: "CTA a ancho completo, total y formulario en su rejilla.".into(),
            path: "demo:checkout-after".into(),
            width: 390,
            height: 844,
        },
        notes: vec!["viewport 390×844".into(), "sin overflow horizontal".into()],
        pr: Some(PullRequest {
            number: 482,
            title: "Checkout móvil a 390px".into(),
            url: "https://github.com/medstone/medstone-web/pull/482".into(),
            branch: "fix/checkout-390".into(),
            base: "main".into(),
            additions: 46,
            deletions: 12,
            checks_passed: 14,
            checks_total: 14,
            mergeable: Some(true),
            updated_at: seconds_ago(60),
            files: Vec::new(),
        }),
        files_changed: 3,
        checks_passed: 14,
        checks_total: 14,
    }
}

fn fact(text: &str, warn: bool) -> GateFact {
    GateFact {
        text: text.into(),
        warn,
    }
}

fn rls_gate() -> Gate {
    Gate {
        id: "gate-rls-audit".into(),
        title: "Políticas RLS para auditoría".into(),
        summary: "Activa RLS en `audit_events` y `audit_exports` y añade tres políticas por organización. Sin cambios destructivos.".into(),
        facts: vec![
            fact("2 tablas con RLS", false),
            fact("3 políticas nuevas", false),
            fact("1 política permisiva eliminada", true),
            fact(
                "audit_exports no tiene política de DELETE y no se añadió: hasta decidir quién borra, solo service_role puede borrar exportaciones, y las de más de 90 días se quedan en la tabla",
                true,
            ),
        ],
        files: vec![file(
            "supabase/migrations/20261221_rls_audit.sql",
            17,
            1,
            vec![
                hunk("@@ -3,1 +3,17 @@"),
                del(
                    3,
                    r#"create policy "audit_read_all" on public.audit_events for select using (true);"#,
                ),
                add(3, "alter table public.audit_events enable row level security;"),
                add(4, "alter table public.audit_exports enable row level security;"),
                add(5, ""),
                add(6, r#"create policy "audit_events_select_org""#),
                add(7, "  on public.audit_events for select"),
                add(8, "  to authenticated"),
                add(9, "  using (org_id = (select auth.jwt() ->> 'org_id'));"),
                add(10, ""),
                add(11, r#"create policy "audit_exports_select_org""#),
                add(12, "  on public.audit_exports for select"),
                add(13, "  to authenticated"),
                add(14, "  using (org_id = (select auth.jwt() ->> 'org_id'));"),
                add(15, ""),
                add(16, r#"create policy "audit_insert_service""#),
                add(17, "  on public.audit_events for insert"),
                add(18, "  to service_role"),
                add(19, "  with check (org_id is not null);"),
            ],
        )],
        requested_at: NOW_MS,
    }
}
