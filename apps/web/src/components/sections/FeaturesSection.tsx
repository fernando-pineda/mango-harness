import { useEffect, useRef, useState } from "react"
import { MangoFoldAvatar } from "@/components/avatars"
import { useLang, type LocalizedText } from "@/i18n/lang"
import { ensureGsap, ScrollTrigger, useInView, usePrefersReducedMotion } from "@/lib/motion"

type FeatureIconId =
  | "pinned-top-3"
  | "nested-bot-groups"
  | "sleeping-working-avatars"
  | "per-bot-identity-model"
  | "per-bot-watchers"
  | "recurring-schedules"
  | "self-learning-memory"
  | "mcpjungle-connectors"
  | "floating-agent-drawer"
  | "ui-journeys-browser"
  | "multi-provider-usage"
  | "native-iphone-companion"

interface FeatureItem {
  readonly id: FeatureIconId
  readonly title: LocalizedText
  readonly description: LocalizedText
  readonly badge?: LocalizedText
}

interface FeaturePhase {
  readonly id: string
  readonly index: string
  readonly label: LocalizedText
  readonly heading: LocalizedText
  readonly subtitle: LocalizedText
  readonly items: readonly FeatureItem[]
}

const FEATURE_PHASES: readonly FeaturePhase[] = [
  {
    id: "bots-and-groups",
    index: "01",
    label: { en: "Bots & Groups", es: "Bots y Grupos" },
    heading: {
      en: "Organize every bot in one calm sidebar.",
      es: "Organiza cada bot en una sola barra lateral.",
    },
    subtitle: {
      en: "Persistent bots, nested groups, live activity sorting, and identities synced across desktop and iPhone.",
      es: "Bots persistentes, grupos anidados, orden por actividad e identidades sincronizadas en escritorio e iPhone.",
    },
    items: [
      {
        id: "pinned-top-3",
        title: { en: "Pinned Top-3 & Auto-Sort", es: "Top 3 fijados y orden automático" },
        description: {
          en: "Pin your core bots to the top grid while every bot and group auto-sorts by live activity with zero jitter.",
          es: "Fija tus bots clave arriba mientras cada bot y grupo se ordena por actividad en vivo sin saltos.",
        },
      },
      {
        id: "nested-bot-groups",
        title: { en: "Nested Bot Groups", es: "Grupos de bots anidados" },
        description: {
          en: "Coordinate specialist bots under a supervisor with @mentions and a collapsible right sidebar matching individual bots.",
          es: "Coordina bots especialistas bajo un supervisor con @menciones y barra derecha plegable.",
        },
      },
      {
        id: "sleeping-working-avatars",
        title: { en: "Sleeping & Working Avatars", es: "Avatares dormidos y activos" },
        description: {
          en: "Mix 9 folded shapes, 16 expressions, and 11 colors that animate when working and rest when idle.",
          es: "Combina 9 formas, 16 expresiones y 11 colores que se animan al trabajar y descansan en reposo.",
        },
      },
      {
        id: "per-bot-identity-model",
        title: { en: "Per-Bot Identity & Model", es: "Identidad y modelo por bot" },
        description: {
          en: "Give each bot its own role, soul, folder context, setup overrides, and unified provider + model picker.",
          es: "Asigna rol, identidad, carpeta, reglas propias y selector unificado de proveedor y modelo a cada bot.",
        },
      },
    ],
  },
  {
    id: "automation-and-memory",
    index: "02",
    label: { en: "Automation & Memory", es: "Automatización y Memoria" },
    heading: {
      en: "Automate routines and keep every lesson.",
      es: "Automatiza rutinas y guarda cada aprendizaje.",
    },
    subtitle: {
      en: "Attach watchers, schedules, self-learning reviews, and shared local tools directly to the bots that own them.",
      es: "Asocia watchers, horarios, revisiones autoaprendidas y herramientas locales directo a cada bot dueño.",
    },
    items: [
      {
        id: "per-bot-watchers",
        title: { en: "Per-Bot Watchers", es: "Watchers por bot" },
        description: {
          en: "Route Slack channels, Sentry errors, CI alerts, and webhooks straight to the owning bot or group with lightweight triage.",
          es: "Dirige canales de Slack, errores de Sentry, alertas de CI y webhooks directo al bot o grupo dueño.",
        },
      },
      {
        id: "recurring-schedules",
        title: { en: "Recurring Schedules", es: "Horarios recurrentes" },
        description: {
          en: "Schedule interval, daily, weekly, or multi-day monthly runs and preview each bot's next execution in the sidebar.",
          es: "Programa ejecuciones por intervalo, diarias, semanales o mensuales visibles junto a cada bot.",
        },
      },
      {
        id: "self-learning-memory",
        title: { en: "Self-Learning Memories & Wiki", es: "Memorias y wiki autoaprendidas" },
        description: {
          en: "Read-only background reviews distill durable lessons from bot chats and deployed agents into project Memories & Wiki.",
          es: "Revisiones en solo lectura destilan lecciones de chats y agentes en Memorias y Wiki por proyecto.",
        },
      },
      {
        id: "mcpjungle-connectors",
        title: { en: "Global MCPJungle Connectors", es: "Conectores MCPJungle globales" },
        description: {
          en: "Share one local MCP gateway across every provider with instant per-tool toggles and zero hardcoded blocklists.",
          es: "Comparte un único gateway MCP local entre proveedores con interruptores por herramienta sin bloqueos.",
        },
      },
    ],
  },
  {
    id: "review-and-sync",
    index: "03",
    label: { en: "Review & Sync", es: "Revisión y Sync" },
    heading: {
      en: "Inspect work closely and stay synced.",
      es: "Revisa cada detalle y sigue sincronizado.",
    },
    subtitle: {
      en: "Review isolated agent runs, paired UI captures, live provider quotas, and native iPhone alerts in one loop.",
      es: "Inspecciona agentes aislados, capturas UI, cuotas en vivo y alertas nativas en iPhone desde un solo flujo.",
    },
    items: [
      {
        id: "floating-agent-drawer",
        title: { en: "Floating Deployed-Agent Drawer", es: "Cajón flotante de agentes" },
        description: {
          en: "24px floating card with grouped tool calls, collapsible thinking, and on-demand history outside workspace snapshots.",
          es: "Tarjeta flotante de 24px con herramientas agrupadas, pensamiento plegable e historial bajo demanda.",
        },
      },
      {
        id: "ui-journeys-browser",
        title: { en: "UI Journeys & Live Browser", es: "Journeys UI y navegador en vivo" },
        description: {
          en: "Compare paired Light & Dark captures with pinned comments and stream H.264 browsers with instant takeover.",
          es: "Compara capturas Claro y Oscuro con comentarios fijados y toma control de navegadores H.264 en vivo.",
        },
      },
      {
        id: "multi-provider-usage",
        title: { en: "Multi-Provider Live Usage", es: "Uso en vivo multiproveedor" },
        description: {
          en: "Monitor real quota windows across Claude Code, Codex, Antigravity, OpenCode (incl. Nexus Auto), and ZCode.",
          es: "Consulta cuotas reales en Claude Code, Codex, Antigravity, OpenCode (incl. Nexus Auto) y ZCode.",
        },
      },
      {
        id: "native-iphone-companion",
        title: { en: "Native iPhone Companion", es: "App nativa para iPhone" },
        description: {
          en: "Pair once by QR code over private Tailscale for real-time SwiftUI sync, push alerts, and lockstep signed updates.",
          es: "Empareja una vez por QR vía Tailscale privado con sync SwiftUI, push y actualizaciones firmadas.",
        },
        badge: { en: "v0.1.3", es: "v0.1.3" },
      },
    ],
  },
]

function KineticIcon({
  id,
  animated,
  avatarLabel,
}: {
  readonly id: FeatureIconId
  readonly animated: boolean
  readonly avatarLabel: string
}) {
  if (id === "sleeping-working-avatars") {
    return (
      <MangoFoldAvatar
        shape="pocket"
        eyes="happy"
        hoverEyes="excited"
        color="#f8c48d"
        size={64}
        seed="features-sleeping-working"
        animated={animated}
        interactive
        ariaLabel={avatarLabel}
      />
    )
  }

  switch (id) {
    case "pinned-top-3":
      return (
        <svg viewBox="0 0 96 64" className="mh-feat-svg h-[54px] w-[82px]" aria-hidden="true">
          <rect x="6" y="8" width="22" height="18" rx="6" fill="#1c1c1e" />
          <rect x="37" y="8" width="22" height="18" rx="6" fill="#3a3a3c" />
          <rect x="68" y="8" width="22" height="18" rx="6" fill="#8e8e93" />
          <rect x="6" y="34" width="60" height="8" rx="4" fill="#d4d4d4" className="mh-k-slide-x-a" />
          <rect x="18" y="48" width="52" height="8" rx="4" fill="#1c1c1e" className="mh-k-slide-x-b" />
        </svg>
      )

    case "nested-bot-groups":
      return (
        <svg viewBox="0 0 112 64" className="mh-feat-svg h-[54px] w-[96px]" aria-hidden="true">
          <rect x="8" y="12" width="96" height="40" rx="20" fill="#f5f5f3" stroke="#e5e5e5" strokeWidth="1.5" />
          <circle cx="36" cy="32" r="13" fill="#1c1c1e" className="mh-k-node-a" />
          <circle cx="56" cy="32" r="13" fill="#6e6e73" stroke="#ffffff" strokeWidth="2.5" className="mh-k-node-b" />
          <circle cx="76" cy="32" r="13" fill="#d4d4d4" stroke="#ffffff" strokeWidth="2.5" className="mh-k-node-c" />
        </svg>
      )

    case "per-bot-identity-model":
      return (
        <svg viewBox="0 0 72 72" className="mh-feat-svg h-[56px] w-[56px]" aria-hidden="true">
          <g className="mh-k-spin-steady" style={{ transformOrigin: "36px 36px" }}>
            <rect x="29" y="6" width="14" height="60" rx="7" fill="#1c1c1e" />
            <rect x="29" y="6" width="14" height="60" rx="7" fill="#6e6e73" transform="rotate(60 36 36)" />
            <rect x="29" y="6" width="14" height="60" rx="7" fill="#d4d4d4" transform="rotate(120 36 36)" />
          </g>
          <circle cx="36" cy="36" r="8" fill="#ffffff" />
        </svg>
      )

    case "per-bot-watchers":
      return (
        <svg viewBox="0 0 72 72" className="mh-feat-svg h-[56px] w-[56px]" aria-hidden="true">
          <circle cx="36" cy="36" r="12" fill="none" stroke="#1c1c1e" strokeWidth="2.2" className="mh-k-ring-1" style={{ transformOrigin: "36px 36px" }} />
          <circle cx="36" cy="36" r="12" fill="none" stroke="#8e8e93" strokeWidth="2.2" className="mh-k-ring-2" style={{ transformOrigin: "36px 36px" }} />
          <circle cx="36" cy="36" r="8.5" fill="#1c1c1e" />
        </svg>
      )

    case "recurring-schedules":
      return (
        <svg viewBox="0 0 72 72" className="mh-feat-svg h-[56px] w-[56px]" aria-hidden="true">
          <circle cx="36" cy="36" r="27" fill="none" stroke="#e5e5e5" strokeWidth="1.5" />
          <path d="M36 9 A27 27 0 0 1 63 36 L36 36 Z" fill="#ededeb" />
          <g className="mh-k-clock-tick" style={{ transformOrigin: "36px 36px" }}>
            <rect x="33.75" y="12" width="4.5" height="24" rx="2.25" fill="#1c1c1e" />
            <circle cx="36" cy="36" r="5" fill="#1c1c1e" />
          </g>
        </svg>
      )

    case "self-learning-memory":
      return (
        <svg viewBox="0 0 72 72" className="mh-feat-svg h-[56px] w-[56px]" aria-hidden="true">
          <g className="mh-k-spin-slow" style={{ transformOrigin: "36px 36px" }}>
            {[0, 45, 90, 135].map((angle, i) => (
              <rect
                key={angle}
                x="30"
                y="6"
                width="12"
                height="60"
                rx="6"
                fill={i === 1 ? "#8e8e93" : i === 3 ? "#d4d4d4" : "#1c1c1e"}
                transform={`rotate(${String(angle)} 36 36)`}
              />
            ))}
          </g>
          <circle cx="36" cy="36" r="8" fill="#ffffff" />
        </svg>
      )

    case "mcpjungle-connectors":
      return (
        <svg viewBox="0 0 116 56" className="mh-feat-svg h-[48px] w-[100px]" aria-hidden="true">
          <clipPath id="mh-feat-conveyor-clip">
            <rect x="2" y="8" width="112" height="40" rx="20" />
          </clipPath>
          <rect x="2" y="8" width="112" height="40" rx="20" fill="#f5f5f3" stroke="#e5e5e5" strokeWidth="1.5" />
          <g clipPath="url(#mh-feat-conveyor-clip)">
            <g className="mh-k-conveyor">
              {[-28, 0, 28, 56, 84, 112, 140].map((x, idx) => (
                <rect
                  key={x}
                  x={x}
                  y={16}
                  width={18}
                  height={24}
                  rx={9}
                  fill={idx % 3 === 1 ? "#8e8e93" : idx % 3 === 2 ? "#d4d4d4" : "#1c1c1e"}
                />
              ))}
            </g>
          </g>
        </svg>
      )

    case "floating-agent-drawer":
      return (
        <svg viewBox="0 0 96 64" className="mh-feat-svg h-[54px] w-[82px]" aria-hidden="true">
          <clipPath id="mh-feat-drawer-clip">
            <rect x="6" y="4" width="84" height="56" rx="14" />
          </clipPath>
          <rect x="6" y="4" width="84" height="56" rx="14" fill="#f5f5f3" stroke="#e5e5e5" strokeWidth="1.5" />
          <g clipPath="url(#mh-feat-drawer-clip)">
            <rect x="16" y="12" width="64" height="11" rx="5.5" fill="#1c1c1e" className="mh-k-stack-a" />
            <rect x="16" y="28" width="52" height="11" rx="5.5" fill="#6e6e73" className="mh-k-stack-b" />
            <rect x="16" y="44" width="40" height="11" rx="5.5" fill="#d4d4d4" className="mh-k-stack-c" />
          </g>
        </svg>
      )

    case "ui-journeys-browser":
      return (
        <svg viewBox="0 0 112 58" className="mh-feat-svg h-[50px] w-[96px]" aria-hidden="true">
          <clipPath id="mh-feat-journey-clip">
            <rect x="2" y="4" width="108" height="50" rx="12" />
          </clipPath>
          <rect x="2" y="4" width="108" height="50" rx="12" fill="#f5f5f3" stroke="#e5e5e5" strokeWidth="1.5" />
          <g clipPath="url(#mh-feat-journey-clip)">
            <g className="mh-k-marquee">
              {[0, 1, 2, 3, 4, 5, 6, 7, 8, 9].map((i) => (
                <rect
                  key={i}
                  x={i * 18}
                  y={11}
                  width={12}
                  height={36}
                  rx={4}
                  fill={i % 3 === 0 ? "#1c1c1e" : i % 3 === 1 ? "#8e8e93" : "#d4d4d4"}
                />
              ))}
            </g>
            <g className="mh-k-scan">
              <rect x="16" y="4" width="2" height="50" fill="#1c1c1e" />
            </g>
          </g>
        </svg>
      )

    case "multi-provider-usage":
      return (
        <svg viewBox="0 0 96 64" className="mh-feat-svg h-[54px] w-[82px]" aria-hidden="true">
          <rect x="6" y="10" width="12" height="46" rx="6" fill="#1c1c1e" className="mh-k-bar mh-k-bar-1" style={{ transformOrigin: "12px 56px" }} />
          <rect x="24" y="10" width="12" height="46" rx="6" fill="#3a3a3c" className="mh-k-bar mh-k-bar-2" style={{ transformOrigin: "30px 56px" }} />
          <rect x="42" y="10" width="12" height="46" rx="6" fill="#6e6e73" className="mh-k-bar mh-k-bar-3" style={{ transformOrigin: "48px 56px" }} />
          <rect x="60" y="10" width="12" height="46" rx="6" fill="#8e8e93" className="mh-k-bar mh-k-bar-4" style={{ transformOrigin: "66px 56px" }} />
          <rect x="78" y="10" width="12" height="46" rx="6" fill="#d4d4d4" className="mh-k-bar mh-k-bar-5" style={{ transformOrigin: "84px 56px" }} />
        </svg>
      )

    case "native-iphone-companion":
      return (
        <svg viewBox="0 0 72 72" className="mh-feat-svg h-[56px] w-[56px]" aria-hidden="true">
          <g className="mh-k-implode-tl">
            <path d="M12 12 L28 12 L12 28 Z" fill="#1c1c1e" />
          </g>
          <g className="mh-k-implode-tr">
            <path d="M60 12 L60 28 L44 12 Z" fill="#8e8e93" />
          </g>
          <g className="mh-k-implode-bl">
            <path d="M12 60 L12 44 L28 60 Z" fill="#8e8e93" />
          </g>
          <g className="mh-k-implode-br">
            <path d="M60 60 L44 60 L60 44 Z" fill="#1c1c1e" />
          </g>
          <circle cx="36" cy="36" r="6" fill="#1c1c1e" className="mh-k-pulse" style={{ transformOrigin: "36px 36px" }} />
        </svg>
      )
  }
}

export function FeaturesSection() {
  const { t, pick } = useLang()
  const sectionRef = useRef<HTMLElement>(null)
  const inView = useInView(sectionRef, "160px 0px")
  const reducedMotion = usePrefersReducedMotion()
  const [openPhaseId, setOpenPhaseId] = useState<string>(FEATURE_PHASES[0]?.id ?? "bots-and-groups")

  useEffect(() => {
    const section = sectionRef.current
    if (!section || reducedMotion) return

    const gsap = ensureGsap()
    const mm = gsap.matchMedia()

    const ctx = gsap.context(() => {
      mm.add("(min-width: 1024px)", () => {
        const grids = Array.from(section.querySelectorAll<HTMLElement>(".mh-feat-grid"))
        const cleanups: (() => void)[] = []

        for (const grid of grids) {
          const cards = Array.from(grid.querySelectorAll<HTMLElement>(".mh-feat-card"))
          cards.forEach((card, cardIdx) => {
            gsap.set(card, {
              transformPerspective: 900,
              transformOrigin: "top center",
              rotateX: -40,
              opacity: 0,
            })

            const tween = gsap.to(card, {
              rotateX: 0,
              opacity: 1,
              duration: 0.8,
              delay: (cardIdx % 2) * 0.06,
              ease: "power3.out",
              paused: true,
              clearProps: "transform",
            })

            const trigger = ScrollTrigger.create({
              trigger: card,
              start: "top 92%",
              once: true,
              onEnter: () => {
                tween.play()
              },
            })
            cleanups.push(() => {
              trigger.kill()
            })
          })
        }

        return () => {
          for (const cleanup of cleanups) {
            cleanup()
          }
        }
      })
    }, section)

    return () => {
      mm.revert()
      ctx.revert()
    }
  }, [reducedMotion])

  const shouldAnimate = inView && !reducedMotion

  return (
    <section
      ref={sectionRef}
      id="features"
      data-playing={shouldAnimate ? "true" : "false"}
      className="mh-features relative z-2 w-full bg-[#f5f5f3] py-[var(--section)]"
    >
      <style>{FEATURES_CSS}</style>

      <div className="loopsii-container mx-auto max-w-[var(--size-container-max)]">
        <div className="mb-[calc(var(--u)*56)] flex flex-col gap-[calc(var(--u)*14)] lg:mb-[calc(var(--u)*72)]">
          <div className="flex items-center gap-[calc(var(--u)*10)]">
            <span className="inline-block h-[7px] w-[7px] rounded-[2px] bg-[#1c1c1e]" aria-hidden="true" />
            <p className="loopsii-note m-0 text-[#6e6e73]">
              {t("What's included", "Todo incluido")}
            </p>
          </div>
          <h2 className="loopsii-h2 m-0 max-w-[calc(var(--u)*920)] text-balance text-[#1c1c1e]">
            {t(
              "Built for persistent bots, from first chat to ship.",
              "Hecho para bots persistentes, del primer chat a producción.",
            )}
          </h2>
        </div>

        <div className="flex flex-col lg:gap-[calc(var(--u)*56)]">
          {FEATURE_PHASES.map((phase) => {
            const isOpen = openPhaseId === phase.id
            const headerId = `mh-phase-btn-${phase.id}`
            const panelId = `mh-phase-panel-${phase.id}`

            return (
              <div
                key={phase.id}
                className="mh-feat-phase border-b border-[#e5e5e5] pb-5 last:border-b-0 lg:flex lg:items-start lg:gap-[calc(var(--u)*36)] lg:border-b-0 lg:pb-0"
              >
                <div className="w-full lg:sticky lg:top-[calc(var(--nav-space)+var(--u)*24)] lg:w-[32%] lg:shrink-0 lg:self-start lg:pt-[calc(var(--u)*8)]">
                  <button
                    id={headerId}
                    type="button"
                    aria-expanded={isOpen}
                    aria-controls={panelId}
                    onClick={() => {
                      setOpenPhaseId((prev) => (prev === phase.id ? "" : phase.id))
                    }}
                    className="flex w-full cursor-pointer items-start justify-between gap-4 py-4 text-left lg:pointer-events-none lg:cursor-default lg:py-0"
                  >
                    <div className="flex flex-col items-start gap-[calc(var(--u)*12)]">
                      <div className="inline-flex items-center gap-[8px] rounded-full border border-[#d4d4d4] bg-white px-[12px] py-[6px]">
                        <span
                          className="inline-block h-[6px] w-[6px] rounded-full bg-[#1c1c1e]"
                          aria-hidden="true"
                        />
                        <span className="loopsii-label text-[#1c1c1e]">
                          {phase.index} · {pick(phase.label)}
                        </span>
                      </div>
                      <h3 className="loopsii-h3 m-0 max-w-[calc(var(--u)*460)] text-balance text-[#1c1c1e]">
                        {pick(phase.heading)}
                      </h3>
                      <p className="m-0 hidden max-w-[calc(var(--u)*420)] text-[clamp(14px,calc(var(--u)*16.5),17px)] leading-[1.5] text-[#6e6e73] lg:block">
                        {pick(phase.subtitle)}
                      </p>
                    </div>

                    <span
                      className="mh-feat-plus relative mt-2 inline-block h-[22px] w-[22px] shrink-0 text-[#1c1c1e] lg:hidden"
                      data-open={isOpen ? "true" : "false"}
                      aria-hidden="true"
                    />
                  </button>
                </div>

                <div
                  id={panelId}
                  role="region"
                  aria-labelledby={headerId}
                  className="mh-feat-accordion min-w-0 flex-1"
                  data-open={isOpen ? "true" : "false"}
                >
                  <div className="overflow-hidden lg:overflow-visible">
                    <p className="m-0 pb-4 text-[14px] leading-[1.5] text-[#6e6e73] lg:hidden">
                      {pick(phase.subtitle)}
                    </p>

                    <div className="mh-feat-grid grid grid-cols-1 gap-3.5 sm:grid-cols-2">
                      {phase.items.map((item) => {
                        const badgeText = item.badge ? pick(item.badge) : null

                        return (
                          <article
                            key={item.id}
                            tabIndex={0}
                            className="mh-feat-card group/card relative flex min-h-[196px] flex-col justify-between overflow-hidden rounded-[20px] border border-[#e5e5e5] bg-white p-[clamp(22px,calc(var(--u)*26),28px)] text-[#1c1c1e] outline-none transition-[border-color,box-shadow] duration-300 hover:border-[#d4d4d4] focus-visible:ring-2 focus-visible:ring-[#1c1c1e]/25 lg:min-h-[224px]"
                          >
                            <div className="relative z-1 flex flex-col gap-[10px]">
                              <div className="flex items-start justify-between gap-3">
                                <h4 className="m-0 font-display text-[clamp(19px,calc(var(--u)*23),25px)] font-medium leading-[1.15] tracking-[-0.025em] text-[#1c1c1e] text-balance">
                                  {pick(item.title)}
                                </h4>
                                {badgeText ? (
                                  <span className="inline-flex shrink-0 items-center rounded-full border border-[#e5e5e5] bg-[#ededeb] px-[9px] py-[4px] font-mono text-[10px] font-medium uppercase leading-none tracking-[0.06em] text-[#1c1c1e]">
                                    {badgeText}
                                  </span>
                                ) : (
                                  <span
                                    className="mt-[8px] inline-block h-[6px] w-[6px] shrink-0 rounded-full bg-[#d4d4d4] transition-colors duration-300 group-hover/card:bg-[#1c1c1e]"
                                    aria-hidden="true"
                                  />
                                )}
                              </div>

                              <div className="mh-feat-desc-mask overflow-hidden">
                                <p className="mh-feat-desc m-0 max-w-[42ch] text-[clamp(13.5px,calc(var(--u)*15),15.5px)] leading-[1.46] text-[#6e6e73]">
                                  {pick(item.description)}
                                </p>
                              </div>
                            </div>

                            <div className="relative z-1 mt-auto flex items-end justify-between pt-5">
                              <div className="transition-transform duration-500 ease-[cubic-bezier(0.22,1,0.36,1)] group-hover/card:translate-y-[-2px] group-hover/card:scale-[1.03]">
                                <KineticIcon
                                  id={item.id}
                                  animated={shouldAnimate}
                                  avatarLabel={t("Animated Fold avatar", "Avatar Fold animado")}
                                />
                              </div>
                            </div>
                          </article>
                        )
                      })}
                    </div>
                  </div>
                </div>
              </div>
            )
          })}
        </div>
      </div>
    </section>
  )
}

const FEATURES_CSS = `
.mh-feat-grid {
  perspective: 900px;
}

.mh-feat-card {
  box-shadow: 0 1px 0 rgba(28, 28, 30, 0.03), 0 10px 26px -22px rgba(28, 28, 30, 0.16);
  backface-visibility: hidden;
  will-change: transform, opacity;
}

/* Mobile/tablet exclusive accordion */
.mh-feat-accordion {
  display: grid;
  grid-template-rows: 0fr;
  transition: grid-template-rows 0.56s cubic-bezier(0.65, 0, 0.35, 1);
}

.mh-feat-accordion[data-open="true"] {
  grid-template-rows: 1fr;
}

@media (min-width: 1024px) {
  .mh-feat-accordion {
    display: block;
    grid-template-rows: none;
  }
}

.mh-feat-plus::before,
.mh-feat-plus::after {
  content: "";
  position: absolute;
  top: 50%;
  left: 50%;
  width: 100%;
  height: 1.5px;
  background-color: currentColor;
  transform-origin: center;
  transition: transform 0.48s cubic-bezier(0.65, 0, 0.35, 1);
}

.mh-feat-plus::before {
  transform: translate(-50%, -50%) rotate(0deg);
}

.mh-feat-plus::after {
  transform: translate(-50%, -50%) rotate(90deg);
}

.mh-feat-plus[data-open="true"]::before {
  transform: translate(-50%, -50%) rotate(45deg);
}

.mh-feat-plus[data-open="true"]::after {
  transform: translate(-50%, -50%) rotate(135deg);
}

/* Desktop hover description sweep (always visible on touch & reduced motion) */
@media (min-width: 1024px) and (hover: hover) and (pointer: fine) {
  .mh-feat-desc {
    transform: translate3d(0, 100%, 0);
    opacity: 0;
    transition:
      transform 0.5s cubic-bezier(0.22, 1, 0.36, 1),
      opacity 0.36s ease;
    will-change: transform, opacity;
  }

  .mh-feat-card:hover .mh-feat-desc,
  .mh-feat-card:focus-within .mh-feat-desc {
    transform: translate3d(0, 0%, 0);
    opacity: 1;
  }
}

/* Kinetic SVG GPU Animations (transform & opacity only) */
@keyframes mh-spin-360 {
  from { transform: rotate(0deg); }
  to { transform: rotate(360deg); }
}

@keyframes mh-step-90 {
  0%, 12% { transform: rotate(0deg); }
  25%, 37% { transform: rotate(90deg); }
  50%, 62% { transform: rotate(180deg); }
  75%, 87% { transform: rotate(270deg); }
  100% { transform: rotate(360deg); }
}

@keyframes mh-clock-tick {
  0%, 12% { transform: rotate(0deg); }
  16%, 28% { transform: rotate(30deg); }
  32%, 44% { transform: rotate(60deg); }
  48%, 60% { transform: rotate(90deg); }
  64%, 76% { transform: rotate(120deg); }
  80%, 92% { transform: rotate(150deg); }
  96%, 100% { transform: rotate(180deg); }
}

@keyframes mh-pulse-core {
  0%, 100% { transform: scale(1); }
  50% { transform: scale(1.16); }
}

@keyframes mh-ring-out {
  0% { transform: scale(0.8); opacity: 0.9; }
  100% { transform: scale(2.4); opacity: 0; }
}

@keyframes mh-slide-x {
  0%, 100% { transform: translate3d(0px, 0, 0); }
  50% { transform: translate3d(14px, 0, 0); }
}

@keyframes mh-slide-x-rev {
  0%, 100% { transform: translate3d(10px, 0, 0); }
  50% { transform: translate3d(-10px, 0, 0); }
}

@keyframes mh-bar-wave {
  0%, 100% { transform: scaleY(0.32); }
  50% { transform: scaleY(1); }
}

@keyframes mh-node-left {
  0%, 100% { transform: translate3d(0px, 0, 0); }
  50% { transform: translate3d(12px, 0, 0); }
}

@keyframes mh-node-right {
  0%, 100% { transform: translate3d(0px, 0, 0); }
  50% { transform: translate3d(-12px, 0, 0); }
}

@keyframes mh-node-mid {
  0%, 100% { transform: translate3d(-3px, 0, 0) scale(1); }
  50% { transform: translate3d(3px, 0, 0) scale(1.05); }
}

@keyframes mh-conveyor {
  from { transform: translate3d(0px, 0, 0); }
  to { transform: translate3d(-28px, 0, 0); }
}

@keyframes mh-marquee {
  from { transform: translate3d(0px, 0, 0); }
  to { transform: translate3d(-36px, 0, 0); }
}

@keyframes mh-scan {
  0%, 100% { transform: translate3d(0px, 0, 0); }
  50% { transform: translate3d(76px, 0, 0); }
}

@keyframes mh-stack-float {
  0%, 100% { transform: translate3d(0, 0px, 0); }
  50% { transform: translate3d(0, -3px, 0); }
}

@keyframes mh-imp-tl {
  0%, 100% { transform: translate3d(0, 0, 0); }
  45%, 60% { transform: translate3d(10px, 10px, 0); }
}
@keyframes mh-imp-tr {
  0%, 100% { transform: translate3d(0, 0, 0); }
  45%, 60% { transform: translate3d(-10px, 10px, 0); }
}
@keyframes mh-imp-bl {
  0%, 100% { transform: translate3d(0, 0, 0); }
  45%, 60% { transform: translate3d(10px, -10px, 0); }
}
@keyframes mh-imp-br {
  0%, 100% { transform: translate3d(0, 0, 0); }
  45%, 60% { transform: translate3d(-10px, -10px, 0); }
}

.mh-k-spin-slow { animation: mh-spin-360 9s linear infinite; }
.mh-k-spin-steady { animation: mh-spin-360 5.4s linear infinite; }
.mh-k-clock-tick { animation: mh-clock-tick 3.2s cubic-bezier(0.33, 0, 0.25, 1) infinite; }
.mh-k-pulse { animation: mh-pulse-core 2.6s ease-in-out infinite; }
.mh-k-ring-1 { animation: mh-ring-out 2.4s cubic-bezier(0.22, 1, 0.36, 1) infinite; }
.mh-k-ring-2 { animation: mh-ring-out 2.4s cubic-bezier(0.22, 1, 0.36, 1) 1.2s infinite; }
.mh-k-slide-x-a { animation: mh-slide-x 3.2s ease-in-out infinite; }
.mh-k-slide-x-b { animation: mh-slide-x-rev 2.9s ease-in-out infinite; }
.mh-k-bar { animation: mh-bar-wave 1.9s ease-in-out infinite; }
.mh-k-bar-1 { animation-delay: 0s; }
.mh-k-bar-2 { animation-delay: 0.28s; }
.mh-k-bar-3 { animation-delay: 0.56s; }
.mh-k-bar-4 { animation-delay: 0.84s; }
.mh-k-bar-5 { animation-delay: 1.12s; }
.mh-k-node-a { animation: mh-node-left 2.8s ease-in-out infinite; }
.mh-k-node-b { animation: mh-node-mid 2.4s ease-in-out infinite; }
.mh-k-node-c { animation: mh-node-right 2.8s ease-in-out infinite; }
.mh-k-conveyor { animation: mh-conveyor 1.1s linear infinite; }
.mh-k-marquee { animation: mh-marquee 1.3s linear infinite; }
.mh-k-scan { animation: mh-scan 2.8s ease-in-out infinite; }
.mh-k-stack-a { animation: mh-stack-float 2.4s ease-in-out infinite; }
.mh-k-stack-b { animation: mh-stack-float 2.4s ease-in-out 0.35s infinite; }
.mh-k-stack-c { animation: mh-stack-float 2.4s ease-in-out 0.7s infinite; }
.mh-k-implode-tl { animation: mh-imp-tl 2.6s cubic-bezier(0.22, 1, 0.36, 1) infinite; }
.mh-k-implode-tr { animation: mh-imp-tr 2.6s cubic-bezier(0.22, 1, 0.36, 1) infinite; }
.mh-k-implode-bl { animation: mh-imp-bl 2.6s cubic-bezier(0.22, 1, 0.36, 1) infinite; }
.mh-k-implode-br { animation: mh-imp-br 2.6s cubic-bezier(0.22, 1, 0.36, 1) infinite; }

/* Pause all kinetic SVG animations when offscreen */
.mh-features[data-playing="false"] .mh-feat-svg *,
.mh-features[data-playing="false"] .mh-feat-svg {
  animation-play-state: paused !important;
}

/* Reduced motion safety */
@media (prefers-reduced-motion: reduce) {
  .mh-feat-desc {
    transform: none !important;
    opacity: 1 !important;
    transition: none !important;
  }

  .mh-feat-accordion,
  .mh-feat-plus::before,
  .mh-feat-plus::after {
    transition-duration: 0.01ms !important;
  }

  .mh-feat-svg *,
  .mh-feat-svg {
    animation: none !important;
  }
}
`
