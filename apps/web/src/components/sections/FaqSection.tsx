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
    qEn: "What is Mango Harness today?",
    qEs: "¿Qué es Mango Harness hoy?",
    aEn: "Mango Harness v0.1.3 is a self-hosted, Bots-only workspace where persistent bots and nested bot groups collaborate inside your project folders and spin up isolated deployed agents for heavy work. A thin Rust daemon (mango-harnessd) keeps the native Rune desktop app, SwiftUI iPhone companion, and mh CLI in sync.",
    aEs: "Mango Harness v0.1.3 es un espacio autoalojado solo de Bots donde bots persistentes y grupos anidados colaboran en tus carpetas de proyecto y despliegan agentes aislados para tareas pesadas. Un daemon ligero en Rust (mango-harnessd) sincroniza la app nativa Rune, la app SwiftUI de iPhone y el CLI mh.",
  },
  {
    id: "faq-thin",
    qEn: "What makes the daemon thin?",
    qEs: "¿Por qué el daemon es ligero?",
    aEn: "mango-harnessd handles only sync, SQLite event-sourced persistence, and command routing. It never patches provider harnesses, never injects hidden prompts or hooks, and runs your installed CLIs directly. Desktop, daemon, voxl, and mcpjungle ship and update together from one signed bundle feed.",
    aEs: "mango-harnessd solo gestiona sincronización, persistencia SQLite y enrutamiento de comandos. Nunca modifica los binarios de los proveedores ni inyecta prompts u hooks ocultos, y ejecuta tus CLIs instalados directamente. Escritorio, daemon, voxl y mcpjungle se actualizan en bloque desde un feed firmado.",
  },
  {
    id: "faq-providers",
    qEn: "Which coding providers work with Mango Harness?",
    qEs: "¿Qué proveedores de código funcionan con Mango Harness?",
    aEn: "Mango Harness supports Claude Code (Anthropic), Codex (OpenAI, including bracketed effort models), Antigravity (Google), OpenCode — including Nexus Auto via OpenCode — and ZCode. You sign in locally with each CLI, credentials stay on your hardware, and live usage windows plus clear unavailability reasons appear in Settings.",
    aEs: "Mango Harness soporta Claude Code (Anthropic), Codex (OpenAI, incluidos modelos de esfuerzo), Antigravity (Google), OpenCode — incluido Nexus Auto vía OpenCode — y ZCode. Inicias sesión localmente en cada CLI, tus credenciales quedan en tu equipo y ves ventanas de uso y motivos claros en Ajustes.",
  },
  {
    id: "faq-connect",
    qEn: "How do macOS, Linux, and iPhone TestFlight connect?",
    qEs: "¿Cómo se conectan macOS, Linux y iPhone TestFlight?",
    aEn: "On macOS, the signed Apple Silicon .dmg bundles Mango Harness.app with local mango-harnessd, mh CLI, and mcpjungle ready out of the box. On Linux, run mango-harnessd with optional voxl H.264 browser streaming. Pair the iPhone companion from public TestFlight with a one-time QR code over private Tailscale — zero accounts and zero central relay.",
    aEs: "En macOS, el .dmg firmado para Apple Silicon incluye Mango Harness.app con mango-harnessd local, CLI mh y mcpjungle listos para usar. En Linux ejecuta mango-harnessd con streaming H.264 voxl opcional. Empareja la app de iPhone desde TestFlight público con un código QR único por Tailscale privado, sin cuentas ni servidor central.",
  },
  {
    id: "faq-bots",
    qEn: "How do Bot Groups, per-bot Watchers, Schedules, and deployed agents work?",
    qEs: "¿Cómo funcionan los grupos, Watchers por bot, horarios y agentes desplegados?",
    aEn: "Combine bots into nested groups under a supervisor with @mentions and a collapsible right sidebar. Attach Watchers (Slack, Sentry, CI alerts, webhooks) and interval, daily, weekly, or multi-day monthly schedules directly to each bot or group. Heavy runs open isolated deployed agents inside a 24px floating drawer with grouped tool calls and collapsible thinking.",
    aEs: "Combina bots en grupos anidados bajo un supervisor con @menciones y barra derecha plegable. Asigna Watchers (Slack, Sentry, alertas de CI, webhooks) y horarios por intervalo, diarios, semanales o mensuales directo a cada bot o grupo. Las tareas pesadas abren agentes aislados en un cajón flotante de 24px con herramientas agrupadas y pensamiento plegable.",
  },
  {
    id: "faq-memory",
    qEn: "How do self-learning Memories, Wiki, and MCPJungle Connectors stay private?",
    qEs: "¿Cómo se mantienen privados las Memorias, la Wiki y MCPJungle?",
    aEn: "Everything stays local on your Mac or Linux hardware at $0 with zero cloud lock-in. A lightweight read-only background reviewer distills durable lessons from bot chats and deployed agents into Memories and per-project Wiki. One self-hosted MCPJungle gateway shares tools across all providers with instant per-tool toggles controlled by you.",
    aEs: "Todo queda local en tu equipo Mac o Linux a $0 y sin dependencia en la nube. Un revisor ligero en segundo plano en solo lectura destila lecciones duraderas de chats y agentes en Memorias y Wiki por proyecto. Un único gateway MCPJungle autoalojado comparte herramientas entre todos los proveedores con interruptores por herramienta bajo tu control.",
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
      className="relative z-[2] bg-white py-[calc(var(--u)*96)] max-[479px]:py-[calc(var(--u)*72)]"
    >
      <div className="loopsii-container mx-auto max-w-[2560px]">
        <div className="grid grid-cols-1 gap-12 lg:grid-cols-[0.78fr_1.22fr] lg:gap-14">
          {/* Left sticky intro column */}
          <div className="flex flex-col items-start gap-4 lg:sticky lg:top-[calc(var(--nav-space)+24px)] lg:self-start">
            <p className="loopsii-note m-0 text-[#6e6e73]">
              {t("FAQ", "Preguntas frecuentes")}
            </p>
            <h2 className="loopsii-h2 m-0 max-w-[480px] text-balance text-[#1c1c1e]">
              {t(
                "Good questions, straight answers.",
                "Buenas preguntas, respuestas directas.",
              )}
            </h2>
            <div className="mt-3 flex items-center gap-4">
              <MangoFoldAvatar
                shape="cloud"
                eyes="curious"
                hoverEyes="happy"
                color="#91dcf2"
                size={72}
                seed="faq-cloud"
                interactive
                ariaLabel={t("Curious cloud avatar", "Avatar nube curioso")}
              />
              <a
                href={DOCS_URL}
                target="_blank"
                rel="noopener noreferrer"
                className="text-[14px] font-medium text-[#3a3a3c] underline decoration-[#d4d4d4] underline-offset-4 transition-colors hover:text-[#1c1c1e] hover:decoration-[#1c1c1e]"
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
                  className="border-b border-[#e5e5e5] py-5 first:border-t sm:py-6"
                >
                  <button
                    type="button"
                    aria-expanded={isOpen}
                    aria-controls={answerId}
                    onClick={() => {
                      toggleItem(item.id)
                    }}
                    className="relative flex w-full cursor-pointer items-start justify-between gap-6 pr-12 text-left sm:pr-14"
                  >
                    <h3 className="m-0 font-display text-[19px] font-medium leading-[1.24] tracking-[-0.02em] text-balance text-[#1c1c1e] sm:text-[24px] lg:text-[26px]">
                      {questionText}
                    </h3>
                    <span
                      aria-hidden="true"
                      data-open={isOpen}
                      className="mh-faq-plus absolute top-1 right-0 size-6 shrink-0 text-[#1c1c1e] sm:size-7"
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
                      <p className="mh-faq-answer m-0 max-w-[68ch] pt-4 pr-4 text-[15px] font-normal leading-[1.58] text-[#6e6e73] text-pretty sm:pr-12 sm:text-[16px]">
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
