import { useEffect, useRef, useState, type CSSProperties } from "react"
import { MangoFoldAvatar, type FoldEyesId, type FoldShapeId } from "@/components/avatars"
import { useLang, type LocalizedText } from "@/i18n/lang"
import { ensureGsap, ScrollTrigger, useInView, usePrefersReducedMotion } from "@/lib/motion"

type FeatureIconId =
  | "chief-routing"
  | "isolated-worktrees"
  | "multi-provider-cli"
  | "live-usage-windows"
  | "persistent-bots"
  | "bot-groups"
  | "recurring-schedules"
  | "event-watchers"
  | "mcpjungle-connectors"
  | "per-tool-toggles"
  | "custom-fold-avatars"
  | "ui-journeys-canvas"
  | "pinned-frame-comments"
  | "live-browser-takeover"
  | "self-learning-memories"
  | "project-wiki"
  | "swiftui-iphone-sync"
  | "lockstep-signed-updates"

interface FeatureItem {
  readonly id: FeatureIconId
  readonly title: LocalizedText
  readonly description: LocalizedText
  readonly accent: string
  readonly badge?: LocalizedText
}

interface FeaturePhase {
  readonly id: string
  readonly index: string
  readonly label: LocalizedText
  readonly heading: LocalizedText
  readonly subtitle: LocalizedText
  readonly accent: string
  readonly items: readonly FeatureItem[]
}

const FEATURE_PHASES: readonly FeaturePhase[] = [
  {
    id: "orchestrate",
    index: "01",
    label: { en: "Orchestrate", es: "Orquestar" },
    heading: {
      en: "Turn one prompt into parallel branches.",
      es: "Convierte un prompt en ramas paralelas.",
    },
    subtitle: {
      en: "Route work by #project folder across untouched coding CLIs without losing track of context or limits.",
      es: "Enruta trabajo por carpeta #proyecto en CLIs intactos sin perder contexto ni límites.",
    },
    accent: "#bce6fa",
    items: [
      {
        id: "chief-routing",
        title: { en: "Chief Routing", es: "Enrutamiento con Chief" },
        description: {
          en: "One main agent splits requests by #project folder and deploys parallel specialists with clean handoffs.",
          es: "Un agente principal divide pedidos por carpeta #proyecto y despliega especialistas en paralelo.",
        },
        accent: "#bce6fa",
      },
      {
        id: "isolated-worktrees",
        title: { en: "Isolated Worktrees", es: "Worktrees aislados" },
        description: {
          en: "Every deployed agent runs inside its own git worktree with scoped diffs and zero file collisions.",
          es: "Cada agente desplegado corre en su propio git worktree con diffs acotados y cero colisiones.",
        },
        accent: "#9ec3d5",
      },
      {
        id: "multi-provider-cli",
        title: { en: "Multi-Provider CLI", es: "CLI multiproveedor" },
        description: {
          en: "Run Claude Code, Codex, Antigravity, OpenCode, and ZCode untouched with your existing local sign-in.",
          es: "Ejecuta Claude Code, Codex, Antigravity, OpenCode y ZCode intactos con tu sesión local.",
        },
        accent: "#fa8e66",
      },
      {
        id: "live-usage-windows",
        title: { en: "Live Usage Windows", es: "Ventanas de uso en vivo" },
        description: {
          en: "Watch real provider quota bars and reset timers side by side before dispatching the next batch.",
          es: "Consulta barras de cuota reales y reinicios en paralelo antes de lanzar el siguiente lote.",
        },
        accent: "#c4f041",
      },
    ],
  },
  {
    id: "automate",
    index: "02",
    label: { en: "Automate", es: "Automatizar" },
    heading: {
      en: "Keep persistent bots running your routine.",
      es: "Deja que tus bots sostengan la rutina.",
    },
    subtitle: {
      en: "Assign recurring schedules, group supervisors, event watchers, and shared local tools through one gateway.",
      es: "Asigna horarios, supervisores de grupo, vigilantes y herramientas locales desde un solo gateway.",
    },
    accent: "#c4f041",
    items: [
      {
        id: "persistent-bots",
        title: { en: "Persistent Bots", es: "Bots persistentes" },
        description: {
          en: "Dedicated soul, rules, folder context, and live working or sleeping avatars across sessions.",
          es: "Perfil propio, reglas, carpeta y avatares activos o en reposo persistentes entre sesiones.",
        },
        accent: "#e0f661",
      },
      {
        id: "bot-groups",
        title: { en: "Bot Groups & @Mentions", es: "Grupos y @menciones" },
        description: {
          en: "Group specialist bots under a supervisor with @mentions and clean batched replies in one thread.",
          es: "Agrupa bots especialistas bajo un supervisor con @menciones y respuestas agrupadas en un hilo.",
        },
        accent: "#9ec3d5",
      },
      {
        id: "recurring-schedules",
        title: { en: "Recurring Schedules", es: "Horarios recurrentes" },
        description: {
          en: "Set interval, daily, weekly, or monthly runs and preview each bot's next execution right in the list.",
          es: "Configura ejecuciones por intervalo, diarias, semanales o mensuales visibles en la barra lateral.",
        },
        accent: "#aac2aa",
      },
      {
        id: "event-watchers",
        title: { en: "Event Watchers", es: "Vigilantes de eventos" },
        description: {
          en: "Trigger bots or Chief from incoming alerts, Slack messages, and CI signals without polling loops.",
          es: "Activa bots o a Chief desde alertas, mensajes de Slack y señales de CI sin bucles de espera.",
        },
        accent: "#bce6fa",
      },
      {
        id: "mcpjungle-connectors",
        title: { en: "MCPJungle Connectors", es: "Conectores MCPJungle" },
        description: {
          en: "Bundle one loopback MCP gateway shared by every provider instead of repeating setup per CLI.",
          es: "Comparte un único gateway MCP local entre cada proveedor en vez de configurar cada CLI aparte.",
        },
        accent: "#fa8e66",
      },
      {
        id: "per-tool-toggles",
        title: { en: "Per-Tool Toggles", es: "Interruptores por herramienta" },
        description: {
          en: "Flip individual connector tools on or off instantly with owner control and zero hardcoded blocklists.",
          es: "Activa o desactiva herramientas individuales al instante con control total y sin listas rígidas.",
        },
        accent: "#c4f041",
      },
      {
        id: "custom-fold-avatars",
        title: { en: "Custom Fold Avatars", es: "Avatares Fold personalizados" },
        description: {
          en: "Mix 9 folded shapes, 16 live expressions, and 11 swatches synced identically on desktop and iPhone.",
          es: "Combina 9 formas plegadas, 16 expresiones vivas y 11 tonos idénticos en escritorio e iPhone.",
        },
        accent: "#f3bd77",
      },
    ],
  },
  {
    id: "review",
    index: "03",
    label: { en: "Review", es: "Revisar" },
    heading: {
      en: "Inspect real pixels and live browser views.",
      es: "Revisa píxeles reales y navegadores en vivo.",
    },
    subtitle: {
      en: "Agents publish Light & Dark captures and stream browser sessions directly into the review workspace.",
      es: "Los agentes publican capturas Claro y Oscuro y transmiten navegadores directo al espacio de revisión.",
    },
    accent: "#fa8e66",
    items: [
      {
        id: "ui-journeys-canvas",
        title: { en: "UI Journeys Canvas", es: "Lienzo de journeys UI" },
        description: {
          en: "Compare paired Light and Dark UI captures published directly by agents from finished runs.",
          es: "Compara capturas Claro y Oscuro emparejadas publicadas por los agentes al terminar su tarea.",
        },
        accent: "#fa8e66",
      },
      {
        id: "pinned-frame-comments",
        title: { en: "Pinned Frame Comments", es: "Comentarios fijados" },
        description: {
          en: "Pin numbered threads right onto any screenshot region and route edits straight to the author agent.",
          es: "Fija hilos numerados sobre cualquier zona de la captura y envía ajustes al agente autor.",
        },
        accent: "#9ec3d5",
      },
      {
        id: "live-browser-takeover",
        title: { en: "Live Browser Takeover", es: "Control del navegador en vivo" },
        description: {
          en: "Watch native H.264 agent browser streams and take control anytime for logins or manual checks.",
          es: "Mira streams H.264 nativos del navegador y toma el control para accesos o pruebas manuales.",
        },
        accent: "#aac2aa",
      },
    ],
  },
  {
    id: "scale-and-sync",
    index: "04",
    label: { en: "Scale & Sync", es: "Escalar y Sincronizar" },
    heading: {
      en: "Compound project memory across every device.",
      es: "Acumula memoria del proyecto en cada dispositivo.",
    },
    subtitle: {
      en: "One SQLite-backed daemon keeps desktop, SwiftUI iPhone, CLI, and signed binary updates in lockstep.",
      es: "Un daemon sobre SQLite mantiene escritorio, iPhone SwiftUI, CLI y actualizaciones firmadas en sintonía.",
    },
    accent: "#aac2aa",
    items: [
      {
        id: "self-learning-memories",
        title: { en: "Self-Learning Memories", es: "Memorias autoaprendidas" },
        description: {
          en: "Read-only background reviews capture durable lessons from bot chats and deployed agent runs.",
          es: "Revisiones solo lectura en segundo plano capturan lecciones duraderas de chats y agentes.",
        },
        accent: "#9ec3d5",
      },
      {
        id: "project-wiki",
        title: { en: "Project Wiki", es: "Wiki del proyecto" },
        description: {
          en: "Share architecture notes and team conventions per #project so every new run starts informed.",
          es: "Comparte notas de arquitectura y convenciones por #proyecto para que cada agente arranque informado.",
        },
        accent: "#c4f041",
      },
      {
        id: "swiftui-iphone-sync",
        title: { en: "SwiftUI iPhone Sync", es: "Sync SwiftUI en iPhone" },
        description: {
          en: "Pair once by QR code over private Tailscale for real-time WebSocket sync and push notifications.",
          es: "Empareja una vez por QR sobre Tailscale privado con sync WebSocket y notificaciones push.",
        },
        accent: "#fa8e66",
      },
      {
        id: "lockstep-signed-updates",
        title: { en: "Lockstep Signed Updates", es: "Actualizaciones firmadas" },
        description: {
          en: "Desktop client, daemon, browser streamer, and MCP gateway ship together from one signed bundle feed.",
          es: "Cliente, daemon, streaming y gateway MCP se actualizan juntos desde un único feed firmado.",
        },
        accent: "#bce6fa",
        badge: { en: "v0.1.3 · Live", es: "v0.1.3 · Activo" },
      },
    ],
  },
]

const AVATAR_PREVIEW_SHAPE: FoldShapeId = "pocket"
const AVATAR_PREVIEW_EYES: FoldEyesId = "happy"

function KineticIcon({
  id,
  accent,
  animated,
}: {
  readonly id: FeatureIconId
  readonly accent: string
  readonly animated: boolean
}) {
  if (id === "custom-fold-avatars") {
    return (
      <div className="relative flex h-[76px] w-[76px] items-center justify-center rounded-[18px] bg-[#f6f5f2] transition-transform duration-500 ease-[cubic-bezier(0.22,1,0.36,1)] group-hover/card:scale-[1.06]">
        <MangoFoldAvatar
          shape={AVATAR_PREVIEW_SHAPE}
          eyes={AVATAR_PREVIEW_EYES}
          hoverEyes="excited"
          color={accent}
          size={62}
          seed="features-fold-card"
          animated={animated}
          interactive
        />
      </div>
    )
  }

  switch (id) {
    case "chief-routing":
      return (
        <svg viewBox="0 0 96 64" className="mh-feat-svg h-[58px] w-[88px]" aria-hidden="true">
          <circle cx="48" cy="32" r="26" fill="none" stroke="currentColor" strokeOpacity="0.16" strokeWidth="1.5" />
          <g className="mh-k-spin-slow" style={{ transformOrigin: "48px 32px" }}>
            <circle cx="48" cy="6" r="5" fill={accent} stroke="currentColor" strokeWidth="1.5" />
            <circle cx="25.5" cy="45" r="4.5" fill="currentColor" />
            <circle cx="70.5" cy="45" r="4.5" fill="currentColor" />
          </g>
          <g className="mh-k-pulse" style={{ transformOrigin: "48px 32px" }}>
            <circle cx="48" cy="32" r="10" fill="currentColor" />
          </g>
        </svg>
      )

    case "isolated-worktrees":
      return (
        <svg viewBox="0 0 112 64" className="mh-feat-svg h-[58px] w-[104px]" aria-hidden="true">
          <rect x="4" y="10" width="58" height="10" rx="5" fill="currentColor" className="mh-k-slide-x-a" />
          <rect x="28" y="27" width="66" height="10" rx="5" fill={accent} stroke="currentColor" strokeWidth="1.5" className="mh-k-slide-x-b" />
          <rect x="14" y="44" width="52" height="10" rx="5" fill="currentColor" fillOpacity="0.82" className="mh-k-slide-x-c" />
        </svg>
      )

    case "multi-provider-cli":
      return (
        <svg viewBox="0 0 72 72" className="mh-feat-svg h-[62px] w-[62px]" aria-hidden="true">
          <g className="mh-k-spin-steady" style={{ transformOrigin: "36px 36px" }}>
            <rect x="29" y="6" width="14" height="60" rx="7" fill="currentColor" />
            <rect x="29" y="6" width="14" height="60" rx="7" fill="currentColor" transform="rotate(60 36 36)" />
            <rect x="29" y="6" width="14" height="60" rx="7" fill={accent} transform="rotate(120 36 36)" />
          </g>
          <circle cx="36" cy="36" r="8" fill="#ffffff" />
        </svg>
      )

    case "live-usage-windows":
      return (
        <svg viewBox="0 0 96 64" className="mh-feat-svg h-[58px] w-[88px]" aria-hidden="true">
          <rect x="6" y="10" width="12" height="46" rx="6" fill="currentColor" className="mh-k-bar mh-k-bar-1" style={{ transformOrigin: "12px 56px" }} />
          <rect x="24" y="10" width="12" height="46" rx="6" fill={accent} className="mh-k-bar mh-k-bar-2" style={{ transformOrigin: "30px 56px" }} />
          <rect x="42" y="10" width="12" height="46" rx="6" fill="currentColor" className="mh-k-bar mh-k-bar-3" style={{ transformOrigin: "48px 56px" }} />
          <rect x="60" y="10" width="12" height="46" rx="6" fill="currentColor" fillOpacity="0.65" className="mh-k-bar mh-k-bar-4" style={{ transformOrigin: "66px 56px" }} />
          <rect x="78" y="10" width="12" height="46" rx="6" fill="currentColor" className="mh-k-bar mh-k-bar-5" style={{ transformOrigin: "84px 56px" }} />
        </svg>
      )

    case "persistent-bots":
      return (
        <svg viewBox="0 0 72 72" className="mh-feat-svg h-[62px] w-[62px]" aria-hidden="true">
          <g className="mh-k-step-rotate" style={{ transformOrigin: "36px 36px" }}>
            <path d="M36 8 A28 28 0 0 1 64 36 L36 36 Z" fill="currentColor" />
            <path d="M64 36 A28 28 0 0 1 36 64 L36 36 Z" fill={accent} />
            <path d="M36 64 A28 28 0 0 1 8 36 L36 36 Z" fill="currentColor" />
            <path d="M8 36 A28 28 0 0 1 36 8 L36 36 Z" fill="currentColor" fillOpacity="0.22" />
          </g>
          <circle cx="36" cy="36" r="7" fill="#ffffff" />
        </svg>
      )

    case "bot-groups":
      return (
        <svg viewBox="0 0 112 64" className="mh-feat-svg h-[58px] w-[104px]" aria-hidden="true">
          <rect x="8" y="12" width="96" height="40" rx="20" fill="none" stroke="currentColor" strokeOpacity="0.16" strokeWidth="1.5" />
          <circle cx="36" cy="32" r="14" fill="currentColor" className="mh-k-node-a" />
          <circle cx="56" cy="32" r="14" fill={accent} stroke="#ffffff" strokeWidth="3" className="mh-k-node-b" />
          <circle cx="76" cy="32" r="14" fill="currentColor" stroke="#ffffff" strokeWidth="3" className="mh-k-node-c" />
        </svg>
      )

    case "recurring-schedules":
      return (
        <svg viewBox="0 0 72 72" className="mh-feat-svg h-[62px] w-[62px]" aria-hidden="true">
          <circle cx="36" cy="36" r="27" fill="none" stroke="currentColor" strokeWidth="1.5" strokeOpacity="0.2" />
          <path d="M36 9 A27 27 0 0 1 63 36 L36 36 Z" fill={accent} />
          <g className="mh-k-clock-tick" style={{ transformOrigin: "36px 36px" }}>
            <rect x="33.5" y="12" width="5" height="24" rx="2.5" fill="currentColor" />
            <circle cx="36" cy="36" r="5.5" fill="currentColor" />
          </g>
        </svg>
      )

    case "event-watchers":
      return (
        <svg viewBox="0 0 72 72" className="mh-feat-svg h-[62px] w-[62px]" aria-hidden="true">
          <circle cx="36" cy="36" r="12" fill="none" stroke="currentColor" strokeWidth="2.5" className="mh-k-ring-1" style={{ transformOrigin: "36px 36px" }} />
          <circle cx="36" cy="36" r="12" fill="none" stroke={accent} strokeWidth="3" className="mh-k-ring-2" style={{ transformOrigin: "36px 36px" }} />
          <circle cx="36" cy="36" r="9" fill="currentColor" />
        </svg>
      )

    case "mcpjungle-connectors":
      return (
        <svg viewBox="0 0 116 56" className="mh-feat-svg h-[52px] w-[108px]" aria-hidden="true">
          <clipPath id="mh-conveyor-clip">
            <rect x="2" y="8" width="112" height="40" rx="20" />
          </clipPath>
          <rect x="2" y="8" width="112" height="40" rx="20" fill="none" stroke="currentColor" strokeOpacity="0.14" strokeWidth="1.5" />
          <g clipPath="url(#mh-conveyor-clip)">
            <g className="mh-k-conveyor">
              {[-28, 0, 28, 56, 84, 112, 140].map((x, idx) => (
                <rect
                  key={x}
                  x={x}
                  y={16}
                  width={18}
                  height={24}
                  rx={9}
                  fill={idx % 3 === 1 ? accent : "currentColor"}
                />
              ))}
            </g>
          </g>
        </svg>
      )

    case "per-tool-toggles":
      return (
        <svg viewBox="0 0 104 64" className="mh-feat-svg h-[58px] w-[96px]" aria-hidden="true">
          <rect x="10" y="6" width="84" height="16" rx="8" fill="#f0f0f0" />
          <circle cx="24" cy="14" r="6" fill="currentColor" className="mh-k-toggle-a" />
          <rect x="10" y="25" width="84" height="16" rx="8" fill={accent} />
          <circle cx="80" cy="33" r="6" fill="currentColor" className="mh-k-toggle-b" />
          <rect x="10" y="44" width="84" height="16" rx="8" fill="#f0f0f0" />
          <circle cx="24" cy="52" r="6" fill="currentColor" className="mh-k-toggle-c" />
        </svg>
      )

    case "ui-journeys-canvas":
      return (
        <svg viewBox="0 0 118 56" className="mh-feat-svg h-[52px] w-[110px]" aria-hidden="true">
          <clipPath id="mh-journey-clip">
            <rect x="2" y="6" width="114" height="44" rx="12" />
          </clipPath>
          <g clipPath="url(#mh-journey-clip)">
            <g className="mh-k-marquee">
              {[0, 1, 2, 3, 4, 5, 6, 7, 8, 9].map((i) => (
                <rect
                  key={i}
                  x={i * 18}
                  y={10}
                  width={12}
                  height={36}
                  rx={4}
                  fill={i % 4 === 2 ? accent : "currentColor"}
                  fillOpacity={i % 2 === 0 ? 1 : 0.35}
                />
              ))}
            </g>
          </g>
        </svg>
      )

    case "pinned-frame-comments":
      return (
        <svg viewBox="0 0 100 64" className="mh-feat-svg h-[58px] w-[92px]" aria-hidden="true">
          <clipPath id="mh-cascade-clip">
            <rect x="4" y="4" width="92" height="56" rx="14" />
          </clipPath>
          <rect x="4" y="4" width="92" height="56" rx="14" fill="none" stroke="currentColor" strokeOpacity="0.14" strokeWidth="1.5" />
          <g clipPath="url(#mh-cascade-clip)">
            <g className="mh-k-cascade-1">
              <rect x="14" y="18" width="28" height="12" rx="6" fill="currentColor" transform="rotate(-35 28 24)" />
            </g>
            <g className="mh-k-cascade-2">
              <rect x="38" y="28" width="28" height="12" rx="6" fill={accent} transform="rotate(-35 52 34)" />
            </g>
            <g className="mh-k-cascade-3">
              <rect x="62" y="14" width="28" height="12" rx="6" fill="currentColor" transform="rotate(-35 76 20)" />
            </g>
          </g>
        </svg>
      )

    case "live-browser-takeover":
      return (
        <svg viewBox="0 0 104 64" className="mh-feat-svg h-[58px] w-[96px]" aria-hidden="true">
          <rect x="6" y="8" width="92" height="48" rx="12" fill="none" stroke="currentColor" strokeWidth="2.5" strokeOpacity="0.2" />
          <g className="mh-k-scan">
            <rect x="18" y="16" width="16" height="32" rx="8" fill={accent} />
            <rect x="24" y="14" width="4" height="36" rx="2" fill="currentColor" />
          </g>
          <circle cx="80" cy="24" r="6" fill="currentColor" className="mh-k-pulse-fast" style={{ transformOrigin: "80px 24px" }} />
        </svg>
      )

    case "self-learning-memories":
      return (
        <svg viewBox="0 0 72 72" className="mh-feat-svg h-[62px] w-[62px]" aria-hidden="true">
          <g className="mh-k-spin-slow" style={{ transformOrigin: "36px 36px" }}>
            {[0, 45, 90, 135].map((angle, i) => (
              <rect
                key={angle}
                x="30"
                y="6"
                width="12"
                height="60"
                rx="6"
                fill={i === 1 ? accent : "currentColor"}
                transform={`rotate(${String(angle)} 36 36)`}
              />
            ))}
          </g>
          <circle cx="36" cy="36" r="8" fill="#ffffff" />
        </svg>
      )

    case "project-wiki":
      return (
        <svg viewBox="0 0 88 64" className="mh-feat-svg h-[58px] w-[82px]" aria-hidden="true">
          <clipPath id="mh-stack-clip">
            <rect x="8" y="4" width="72" height="56" rx="12" />
          </clipPath>
          <g clipPath="url(#mh-stack-clip)">
            <rect x="12" y="10" width="64" height="14" rx="7" fill={accent} className="mh-k-stack-a" />
            <rect x="12" y="28" width="64" height="14" rx="7" fill="currentColor" className="mh-k-stack-b" />
            <rect x="12" y="46" width="64" height="14" rx="7" fill="currentColor" fillOpacity="0.35" className="mh-k-stack-c" />
          </g>
        </svg>
      )

    case "swiftui-iphone-sync":
      return (
        <svg viewBox="0 0 72 72" className="mh-feat-svg h-[62px] w-[62px]" aria-hidden="true">
          <g className="mh-k-implode-tl">
            <path d="M12 12 L28 12 L12 28 Z" fill="currentColor" />
          </g>
          <g className="mh-k-implode-tr">
            <path d="M60 12 L60 28 L44 12 Z" fill={accent} />
          </g>
          <g className="mh-k-implode-bl">
            <path d="M12 60 L12 44 L28 60 Z" fill={accent} />
          </g>
          <g className="mh-k-implode-br">
            <path d="M60 60 L44 60 L60 44 Z" fill="currentColor" />
          </g>
          <circle cx="36" cy="36" r="6" fill="currentColor" className="mh-k-pulse" style={{ transformOrigin: "36px 36px" }} />
        </svg>
      )

    case "lockstep-signed-updates":
      return (
        <svg viewBox="0 0 96 64" className="mh-feat-svg h-[58px] w-[88px]" aria-hidden="true">
          <g className="mh-k-spin-steady" style={{ transformOrigin: "30px 32px" }}>
            <circle cx="30" cy="32" r="20" fill="none" stroke="currentColor" strokeWidth="9" strokeDasharray="16 10" />
          </g>
          <g className="mh-k-spin-reverse" style={{ transformOrigin: "66px 32px" }}>
            <circle cx="66" cy="32" r="20" fill="none" stroke={accent} strokeWidth="9" strokeDasharray="16 10" />
          </g>
          <circle cx="30" cy="32" r="5" fill="currentColor" />
          <circle cx="66" cy="32" r="5" fill="currentColor" />
        </svg>
      )
  }
}

export function FeaturesSection() {
  const { t, pick } = useLang()
  const sectionRef = useRef<HTMLElement>(null)
  const inView = useInView(sectionRef, "160px 0px")
  const reducedMotion = usePrefersReducedMotion()
  const [openPhaseId, setOpenPhaseId] = useState<string>(FEATURE_PHASES[0]?.id ?? "orchestrate")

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
              rotateX: -48,
              opacity: 0,
            })

            const tween = gsap.to(card, {
              rotateX: 0,
              opacity: 1,
              duration: 0.85,
              delay: (cardIdx % 3) * 0.05,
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
      className="mh-features relative z-2 w-full py-[var(--section)]"
    >
      <style>{FEATURES_CSS}</style>

      <div className="loopsii-container mx-auto max-w-[var(--size-container-max)]">
        <div className="mb-[calc(var(--spacing)*64)] flex flex-col gap-[calc(var(--spacing)*16)] lg:mb-[calc(var(--spacing)*80)]">
          <div className="flex items-center gap-[calc(var(--spacing)*10)]">
            <span className="inline-block h-[8px] w-[8px] rounded-[2px] bg-[#c4f041]" aria-hidden="true" />
            <p className="loopsii-note m-0 text-black/70">
              {t("What's included", "Todo incluido")}
            </p>
          </div>
          <h2 className="loopsii-h2 m-0 max-w-[calc(var(--spacing)*960)] text-balance text-black">
            {t(
              "Everything you need, at every workflow stage.",
              "Todo lo que necesitas, en cada etapa del flujo.",
            )}
          </h2>
        </div>

        <div className="flex flex-col lg:gap-[calc(var(--spacing)*48)]">
          {FEATURE_PHASES.map((phase) => {
            const isOpen = openPhaseId === phase.id
            const headerId = `mh-phase-btn-${phase.id}`
            const panelId = `mh-phase-panel-${phase.id}`

            return (
              <div
                key={phase.id}
                className="mh-feat-phase border-b border-black/15 pb-5 last:border-b-0 lg:flex lg:items-start lg:gap-[calc(var(--spacing)*24)] lg:border-b-0 lg:pb-0"
              >
                <div className="w-full lg:sticky lg:top-[calc(var(--nav-space)+var(--spacing)*24)] lg:w-[32%] lg:shrink-0 lg:self-start lg:pt-[calc(var(--spacing)*14)]">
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
                    <div className="flex flex-col items-start gap-[calc(var(--spacing)*12)]">
                      <div className="inline-flex items-center gap-[8px] rounded-full border border-black/80 px-[11px] py-[5px]">
                        <span
                          className="inline-block h-[7px] w-[7px] rounded-full"
                          style={{ backgroundColor: phase.accent }}
                          aria-hidden="true"
                        />
                        <span className="loopsii-label text-black">
                          {phase.index} · {pick(phase.label)}
                        </span>
                      </div>
                      <h3 className="loopsii-h3 m-0 max-w-[calc(var(--spacing)*460)] text-balance text-black">
                        {pick(phase.heading)}
                      </h3>
                      <p className="m-0 hidden max-w-[calc(var(--spacing)*420)] text-[clamp(14px,calc(var(--spacing)*17),18px)] leading-[1.48] text-black/62 lg:block">
                        {pick(phase.subtitle)}
                      </p>
                    </div>

                    <span
                      className="mh-feat-plus relative mt-2 inline-block h-[24px] w-[24px] shrink-0 text-black lg:hidden"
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
                    <p className="m-0 pb-4 text-[14px] leading-[1.5] text-black/62 lg:hidden">
                      {pick(phase.subtitle)}
                    </p>

                    <div className="mh-feat-grid grid grid-cols-1 gap-[10px] sm:grid-cols-2 lg:grid-cols-3">
                      {phase.items.map((item) => {
                        const badgeText = item.badge ? pick(item.badge) : null
                        const cardStyle = {
                          "--feat-accent": item.accent,
                        } as CSSProperties

                        return (
                          <article
                            key={item.id}
                            tabIndex={0}
                            style={cardStyle}
                            className="mh-feat-card group/card relative flex min-h-[168px] flex-col justify-between overflow-hidden rounded-[20px] bg-white p-[clamp(18px,calc(var(--spacing)*22),26px)] text-black outline-none ring-black/20 transition-shadow duration-300 focus-visible:ring-2 sm:min-h-[192px] lg:aspect-square lg:min-h-0"
                          >
                            <div className="relative z-1 flex flex-col gap-[10px]">
                              <div className="flex items-start justify-between gap-2">
                                <h4 className="m-0 font-display text-[clamp(19px,calc(var(--spacing)*25),28px)] font-medium leading-[1.1] tracking-[-0.025em] text-black text-balance">
                                  {pick(item.title)}
                                </h4>
                                {badgeText ? (
                                  <span
                                    className="inline-flex shrink-0 items-center rounded-full px-[8px] py-[4px] font-mono text-[10px] font-medium uppercase leading-none tracking-[0.06em] text-black"
                                    style={{ backgroundColor: item.accent }}
                                  >
                                    {badgeText}
                                  </span>
                                ) : (
                                  <span
                                    className="mt-[6px] inline-block h-[7px] w-[7px] shrink-0 rounded-full opacity-80 transition-transform duration-300 group-hover/card:scale-125"
                                    style={{ backgroundColor: item.accent }}
                                    aria-hidden="true"
                                  />
                                )}
                              </div>

                              <div className="mh-feat-desc-mask overflow-hidden">
                                <p className="mh-feat-desc m-0 text-[clamp(13px,calc(var(--spacing)*15),16px)] leading-[1.42] text-black/68">
                                  {pick(item.description)}
                                </p>
                              </div>
                            </div>

                            <div className="relative z-1 mt-auto flex items-end justify-between pt-4">
                              <div className="transition-transform duration-500 ease-[cubic-bezier(0.22,1,0.36,1)] group-hover/card:translate-y-[-2px] group-hover/card:scale-[1.04]">
                                <KineticIcon
                                  id={item.id}
                                  accent={item.accent}
                                  animated={shouldAnimate}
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
  box-shadow: 0 1px 0 rgba(0, 0, 0, 0.04), 0 8px 24px -18px rgba(0, 0, 0, 0.14);
  backface-visibility: hidden;
  will-change: transform, opacity;
}

/* Mobile/tablet exclusive accordion */
.mh-feat-accordion {
  display: grid;
  grid-template-rows: 0fr;
  transition: grid-template-rows 0.58s cubic-bezier(0.65, 0, 0.35, 1);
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
  transition: transform 0.5s cubic-bezier(0.65, 0, 0.35, 1);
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
      transform 0.52s cubic-bezier(0.22, 1, 0.36, 1),
      opacity 0.38s ease;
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

@keyframes mh-spin-rev {
  from { transform: rotate(360deg); }
  to { transform: rotate(0deg); }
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
  50% { transform: translate3d(16px, 0, 0); }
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
  50% { transform: translate3d(14px, 0, 0); }
}

@keyframes mh-node-right {
  0%, 100% { transform: translate3d(0px, 0, 0); }
  50% { transform: translate3d(-14px, 0, 0); }
}

@keyframes mh-node-mid {
  0%, 100% { transform: translate3d(-4px, 0, 0) scale(1); }
  50% { transform: translate3d(4px, 0, 0) scale(1.06); }
}

@keyframes mh-conveyor {
  from { transform: translate3d(0px, 0, 0); }
  to { transform: translate3d(-28px, 0, 0); }
}

@keyframes mh-marquee {
  from { transform: translate3d(0px, 0, 0); }
  to { transform: translate3d(-36px, 0, 0); }
}

@keyframes mh-toggle-on {
  0%, 40% { transform: translate3d(0px, 0, 0); }
  55%, 90% { transform: translate3d(56px, 0, 0); }
  100% { transform: translate3d(0px, 0, 0); }
}

@keyframes mh-toggle-off {
  0%, 40% { transform: translate3d(0px, 0, 0); }
  55%, 90% { transform: translate3d(-56px, 0, 0); }
  100% { transform: translate3d(0px, 0, 0); }
}

@keyframes mh-cascade {
  0% { transform: translate3d(-14px, -14px, 0); opacity: 0; }
  35%, 65% { transform: translate3d(0px, 0px, 0); opacity: 1; }
  100% { transform: translate3d(16px, 16px, 0); opacity: 0; }
}

@keyframes mh-scan {
  0%, 100% { transform: translate3d(0px, 0, 0); }
  50% { transform: translate3d(44px, 0, 0); }
}

@keyframes mh-stack-float {
  0%, 100% { transform: translate3d(0, 0px, 0); }
  50% { transform: translate3d(0, -4px, 0); }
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
.mh-k-spin-reverse { animation: mh-spin-rev 5.4s linear infinite; }
.mh-k-step-rotate { animation: mh-step-90 4.2s cubic-bezier(0.33, 0, 0.25, 1) infinite; }
.mh-k-clock-tick { animation: mh-clock-tick 3.2s cubic-bezier(0.33, 0, 0.25, 1) infinite; }
.mh-k-pulse { animation: mh-pulse-core 2.6s ease-in-out infinite; }
.mh-k-pulse-fast { animation: mh-pulse-core 1.8s ease-in-out infinite; }
.mh-k-ring-1 { animation: mh-ring-out 2.4s cubic-bezier(0.22, 1, 0.36, 1) infinite; }
.mh-k-ring-2 { animation: mh-ring-out 2.4s cubic-bezier(0.22, 1, 0.36, 1) 1.2s infinite; }
.mh-k-slide-x-a { animation: mh-slide-x 3.2s ease-in-out infinite; }
.mh-k-slide-x-b { animation: mh-slide-x-rev 2.9s ease-in-out infinite; }
.mh-k-slide-x-c { animation: mh-slide-x 3.6s ease-in-out 0.4s infinite; }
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
.mh-k-toggle-a { animation: mh-toggle-on 3.2s cubic-bezier(0.3, 1.3, 0.4, 1) infinite; }
.mh-k-toggle-b { animation: mh-toggle-off 3.2s cubic-bezier(0.3, 1.3, 0.4, 1) 0.45s infinite; }
.mh-k-toggle-c { animation: mh-toggle-on 3.2s cubic-bezier(0.3, 1.3, 0.4, 1) 0.9s infinite; }
.mh-k-cascade-1 { animation: mh-cascade 2.4s cubic-bezier(0.22, 1, 0.36, 1) infinite; }
.mh-k-cascade-2 { animation: mh-cascade 2.4s cubic-bezier(0.22, 1, 0.36, 1) 0.7s infinite; }
.mh-k-cascade-3 { animation: mh-cascade 2.4s cubic-bezier(0.22, 1, 0.36, 1) 1.4s infinite; }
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
