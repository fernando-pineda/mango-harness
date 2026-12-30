import { useCallback, useState } from "react"
import { MangoFoldAvatar } from "@/components/avatars"
import { DOCS_URL } from "@/data/links"
import { useLang } from "@/i18n/lang"

interface FaqEntry {
  readonly id: string
  readonly qEn: string
  readonly qEs: string
  readonly aEn: string
  readonly aEs: string
}

const FAQ_ENTRIES: readonly FaqEntry[] = [
  {
    id: "faq-what",
    qEn: "What is Mango Harness?",
    qEs: "¿Qué es Mango Harness?",
    aEn: "Mango Harness is a self-hosted workspace where you talk to one main agent (Chief) and Chief routes tasks to isolated deployed agents per #project folder. A thin Rust daemon (mango-harnessd) keeps one event-sourced workspace in sync across the native Rune desktop app, the SwiftUI iPhone companion, and the mh CLI.",
    aEs: "Mango Harness es un espacio de trabajo autoalojado donde hablas con un agente principal (Chief) y él dirige tareas a agentes desplegados aislados por carpeta #proyecto. Un daemon ligero en Rust (mango-harnessd) sincroniza todo entre la app nativa Rune, la app SwiftUI de iPhone y el CLI mh.",
  },
  {
    id: "faq-thin",
    qEn: "What makes the daemon 'thin'?",
    qEs: "¿Por qué el daemon es 'ligero'?",
    aEn: "mango-harnessd handles only sync, SQLite session persistence, and command routing. It never patches provider harnesses, never injects hidden hooks or prompts, and runs your installed coding CLIs directly. Desktop, daemon, voxl, and mcpjungle update together in lockstep from one signed bundle (v0.1.3).",
    aEs: "mango-harnessd solo gestiona sincronización, persistencia en SQLite y enrutamiento de comandos. Nunca modifica los binarios de los proveedores ni inyecta hooks ocultos, y ejecuta tus CLIs instalados directamente. Escritorio, daemon, voxl y mcpjungle se actualizan en bloque desde un paquete firmado (v0.1.3).",
  },
  {
    id: "faq-providers",
    qEn: "Which coding providers work with Mango Harness?",
    qEs: "¿Qué proveedores de código funcionan con Mango Harness?",
    aEn: "Mango Harness supports Claude Code (Anthropic), Codex (OpenAI, including bracketed effort models), Antigravity (Google), OpenCode — including Nexus Auto via OpenCode — and ZCode. You sign in locally with each CLI, credentials stay on your hardware, and live usage windows are tracked for supported providers.",
    aEs: "Mango Harness soporta Claude Code (Anthropic), Codex (OpenAI, incluidos modelos de esfuerzo), Antigravity (Google), OpenCode — incluido Nexus Auto vía OpenCode — y ZCode. Inicias sesión localmente en cada CLI, tus credenciales quedan en tu equipo y se muestran ventanas de uso en vivo.",
  },
  {
    id: "faq-connect",
    qEn: "How do macOS, Linux, and iPhone connect?",
    qEs: "¿Cómo se conectan macOS, Linux y iPhone?",
    aEn: "On macOS, the signed Apple Silicon .dmg bundles Mango Harness.app with a local mango-harnessd daemon, mh CLI, and mcpjungle so you can start right away. On Linux, run mango-harnessd with optional voxl H.264 browser streaming. Pair the iPhone companion from public TestFlight using a one-time QR code over your private Tailscale network — no accounts and no central server.",
    aEs: "En macOS, el .dmg firmado para Apple Silicon incluye Mango Harness.app junto con mango-harnessd local, CLI mh y mcpjungle para empezar al instante. En Linux ejecuta mango-harnessd con streaming voxl H.264 opcional. Vincula la app de iPhone desde TestFlight público con un código QR único por Tailscale privado, sin cuentas ni servidor central.",
  },
  {
    id: "faq-bots",
    qEn: "What are persistent bots, bot groups, and schedules?",
    qEs: "¿Qué son los bots persistentes, grupos y horarios?",
    aEn: "Persistent bots stay alive with their own memory, instructions, living/sleeping Fold avatar, and setup overrides. Combine them into supervised bot groups with @mentions and recurring tasks on interval, daily, weekly, or multi-day monthly schedules — all synced into one conversation on desktop and iPhone.",
    aEs: "Los bots persistentes permanecen activos con memoria propia, instrucciones, avatar Fold vivo/en reposo y configuración independiente. Agrúpalos en equipos supervisados con @menciones y tareas recurrentes por intervalo, diarias, semanales o mensuales de varios días — todo sincronizado entre escritorio y iPhone.",
  },
  {
    id: "faq-watchers",
    qEn: "How do bot-scoped Watchers and MCPJungle Connectors work?",
    qEs: "¿Cómo funcionan los Watchers y conectores MCPJungle?",
    aEn: "Watchers monitor external events like Slack channels, Sentry errors, or webhooks with debounce and lightweight triage before escalating actionable items to Chief or assigned bots. Connectors share one self-hosted MCPJungle endpoint across Chief and every agent with full per-tool toggles controlled by you — zero hardcoded tool blocklists.",
    aEs: "Los Watchers supervisan eventos externos como canales de Slack, errores de Sentry o webhooks con debounce y triaje ligero antes de escalar lo importante. Los conectores comparten un único endpoint MCPJungle autoalojado con control total por herramienta para ti — sin bloqueos forzados.",
  },
  {
    id: "faq-journeys",
    qEn: "How do UI Journeys and self-learning Memories & Wiki work?",
    qEs: "¿Cómo funcionan los Journeys de UI y el autoaprendizaje?",
    aEn: "Agents publish Light and Dark UI screen captures as Journeys where every pinned comment routes directly back to the author agent. In the background, a configurable lightweight provider reviews completed runs in read-only isolation and distills decisions, lessons, and avoided mistakes into Memories and per-project Wiki without blocking chat.",
    aEs: "Los agentes publican capturas de UI en modo claro y oscuro como Journeys donde cada comentario fijado vuelve al agente autor. En segundo plano, un proveedor ligero configurable revisa las sesiones terminadas en solo lectura y destila decisiones, lecciones y errores evitados en Memorias y Wiki por proyecto.",
  },
  {
    id: "faq-privacy",
    qEn: "Is Mango Harness free, private, and bilingual?",
    qEs: "¿Mango Harness es gratis, privado y bilingüe?",
    aEn: "Yes. Mango Harness is $0 and completely self-hosted on your own Mac or Linux machine — no accounts, no central cloud storing your conversations or code, and full English & Spanish parity across desktop, iOS, and this site.",
    aEs: "Sí. Mango Harness cuesta $0 y es completamente autoalojado en tu propia Mac o máquina Linux — sin cuentas ni nube central guardando tus chats o código, con paridad completa en inglés y español en escritorio, iOS y este sitio.",
  },
]

export function FaqSection() {
  const { t } = useLang()
  const [openIds, setOpenIds] = useState<ReadonlySet<string>>(
    () => new Set<string>(["faq-what"]),
  )

  const toggleItem = useCallback((id: string) => {
    setOpenIds((prev) => {
      const next = new Set(prev)
      if (next.has(id)) {
        next.delete(id)
      } else {
        next.add(id)
      }
      return next
    })
  }, [])

  return (
    <section
      id="faq"
      className="relative z-[2] py-[calc(var(--spacing)*100)] max-[479px]:py-[calc(var(--spacing)*80)]"
    >
      <div className="loopsii-container mx-auto max-w-[2560px]">
        <div className="grid grid-cols-1 gap-12 lg:grid-cols-[0.8fr_1.2fr] lg:gap-12">
          {/* Left sticky intro column */}
          <div className="flex flex-col items-start gap-4 lg:sticky lg:top-[calc(var(--nav-space)+24px)] lg:self-start">
            <p className="loopsii-note text-black/65">
              {t("FAQ", "Preguntas frecuentes")}
            </p>
            <h2 className="loopsii-h2 max-w-[520px] text-balance text-black">
              {t(
                "Good questions, straight answers.",
                "Buenas preguntas, respuestas directas.",
              )}
            </h2>
            <div className="mt-2 flex items-center gap-4">
              <MangoFoldAvatar
                shape="cloud"
                eyes="curious"
                hoverEyes="happy"
                color="#91dcf2"
                size={76}
                seed="faq-cloud"
                interactive
                ariaLabel={t("Curious cloud avatar", "Avatar nube curioso")}
              />
              <a
                href={DOCS_URL}
                target="_blank"
                rel="noopener noreferrer"
                className="text-[14px] font-medium text-black/70 underline decoration-black/25 underline-offset-4 transition-colors hover:text-black hover:decoration-black"
              >
                {t("Read architecture docs", "Leer docs de arquitectura")}
              </a>
            </div>
          </div>

          {/* Right CSS grid-rows accordion column */}
          <div className="flex flex-col">
            {FAQ_ENTRIES.map((item) => {
              const isOpen = openIds.has(item.id)
              const answerId = `${item.id}-answer`
              const questionText = t(item.qEn, item.qEs)
              const answerText = t(item.aEn, item.aEs)

              return (
                <div
                  key={item.id}
                  id={item.id}
                  className="border-b border-black/20 py-5 first:border-t sm:py-6"
                >
                  <button
                    type="button"
                    aria-expanded={isOpen}
                    aria-controls={answerId}
                    onClick={() => {
                      toggleItem(item.id)
                    }}
                    className="relative flex w-full cursor-pointer items-start justify-between gap-6 pr-12 text-left sm:pr-16"
                  >
                    <h3 className="text-[19px] font-semibold leading-[1.24] tracking-[-0.02em] text-balance text-black sm:text-[26px] lg:text-[30px]">
                      {questionText}
                    </h3>
                    <span
                      aria-hidden="true"
                      data-open={isOpen}
                      className="mh-faq-plus absolute top-1 right-0 size-7 shrink-0 text-black sm:size-8"
                    />
                  </button>

                  <div
                    id={answerId}
                    role="region"
                    aria-label={questionText}
                    data-open={isOpen}
                    inert={!isOpen}
                    className="mh-faq-panel"
                  >
                    <div className="min-h-0 overflow-hidden">
                      <p className="mh-faq-answer max-w-[720px] pt-4 pr-4 text-[15px] font-normal leading-[1.55] text-black/80 text-pretty sm:pr-12 sm:text-[17px]">
                        {answerText}
                      </p>
                    </div>
                  </div>
                </div>
              )
            })}
          </div>
        </div>
      </div>
    </section>
  )
}
