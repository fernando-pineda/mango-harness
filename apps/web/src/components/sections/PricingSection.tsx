import { useCallback, useEffect, useRef, useState } from "react"
import { MangoFoldAvatar, type FoldEyesId, type FoldShapeId } from "@/components/avatars"
import { LoopsiiButton } from "@/components/ui/LoopsiiButton"
import { ALL_RELEASES_URL, GITHUB_URL, RELEASES_URL, TESTFLIGHT_URL } from "@/data/links"
import { useLang } from "@/i18n/lang"
import { usePrefersReducedMotion } from "@/lib/motion"

type PlanMode = "macos" | "linux"

interface PlanSpec {
  readonly id: PlanMode
  readonly bg: string
  readonly titleEn: string
  readonly titleEs: string
  readonly periodEn: string
  readonly periodEs: string
  readonly subEn: string
  readonly subEs: string
  readonly summaryEn: string
  readonly summaryEs: string
  readonly avatarShape: FoldShapeId
  readonly avatarEyes: FoldEyesId
  readonly avatarHoverEyes: FoldEyesId
  readonly avatarColor: string
  readonly ctaHref: string
  readonly ctaEn: string
  readonly ctaEs: string
  readonly items: readonly { readonly en: string; readonly es: string }[]
}

const PLANS: Record<PlanMode, PlanSpec> = {
  macos: {
    id: "macos",
    bg: "#c4f041",
    titleEn: "macOS Local",
    titleEs: "macOS Local",
    periodEn: "/ self-hosted",
    periodEs: "/ autoalojado",
    subEn: "Signed Apple Silicon .dmg · local daemon",
    subEs: "DMG Apple Silicon firmado · daemon local",
    summaryEn:
      "Drag Mango Harness.app to Applications and start immediately with a bundled local mango-harnessd daemon, mh CLI, and mcpjungle gateway — zero cloud accounts.",
    summaryEs:
      "Arrastra Mango Harness.app a Aplicaciones y empieza al instante con mango-harnessd local, CLI mh y gateway mcpjungle incluidos — sin cuentas en la nube.",
    avatarShape: "pocket",
    avatarEyes: "happy",
    avatarHoverEyes: "excited",
    avatarColor: "#18181b",
    ctaHref: RELEASES_URL,
    ctaEn: "Download Latest Release (macOS / Linux)",
    ctaEs: "Descargar última versión (macOS / Linux)",
    items: [
      {
        en: "Signed & notarized Apple Silicon .dmg bundling Mango Harness.app, local daemon, mh CLI & mcpjungle",
        es: "DMG para Apple Silicon firmado y notarizado con la app, daemon local, CLI mh y mcpjungle incluidos",
      },
      {
        en: "Chief routes #project folders to isolated git worktrees across Claude Code, Codex, Antigravity, OpenCode & ZCode",
        es: "Chief dirige carpetas #proyecto hacia worktrees de git aislados en Claude Code, Codex, Antigravity, OpenCode y ZCode",
      },
      {
        en: "Persistent bots, supervised bot groups, @mentions & recurring schedules (interval, daily, weekly, monthly)",
        es: "Bots persistentes, grupos supervisados, @menciones y tareas recurrentes (intervalo, diario, semanal, mensual)",
      },
      {
        en: "Light & Dark UI Journeys with pinned comment threads that route straight back to the author agent",
        es: "Journeys de UI en modo claro y oscuro con comentarios fijados que vuelven directo al agente autor",
      },
      {
        en: "Self-learning Memories & per-project Wiki reviewed in read-only isolation, plus global MCPJungle connectors",
        es: "Memorias y Wiki por proyecto revisados en solo lectura, además de conectores globales MCPJungle",
      },
    ],
  },
  linux: {
    id: "linux",
    bg: "#bce6fa",
    titleEn: "Linux + iPhone",
    titleEs: "Linux + iPhone",
    periodEn: "/ self-hosted",
    periodEs: "/ autoalojado",
    subEn: "mango-harnessd + voxl · Tailscale QR pairing",
    subEs: "mango-harnessd + voxl · QR por Tailscale",
    summaryEn:
      "Run mango-harnessd on your Linux workstation or server with native voxl browser streaming, then pair the SwiftUI iPhone app in seconds over your private Tailscale network.",
    summaryEs:
      "Ejecuta mango-harnessd en tu equipo o servidor Linux con streaming de navegador voxl y vincula la app SwiftUI de iPhone en segundos por tu red privada de Tailscale.",
    avatarShape: "cloud",
    avatarEyes: "curious",
    avatarHoverEyes: "happy",
    avatarColor: "#f8c48d",
    ctaHref: TESTFLIGHT_URL,
    ctaEn: "Join Public iPhone TestFlight",
    ctaEs: "Unirse a TestFlight público de iPhone",
    items: [
      {
        en: "Linux x86_64 mango-harnessd daemon, native Rune desktop app & lockstep signed mh-bundle auto-updates",
        es: "Daemon mango-harnessd para Linux x86_64, app nativa Rune y actualizaciones firmadas en bloque con mh-bundle",
      },
      {
        en: "Bundled voxl H.264 browser streaming with one persistent profile & instant Take control handoff",
        es: "Streaming de navegador H.264 con voxl integrado, perfil persistente y toma de control instantánea",
      },
      {
        en: "Native SwiftUI iPhone companion on public TestFlight with push alerts & real-time workspace sync",
        es: "App nativa SwiftUI para iPhone en TestFlight público con notificaciones push y sync en tiempo real",
      },
      {
        en: "One-time QR code pairing over private Tailscale — zero accounts, zero central relay storing your code",
        es: "Emparejamiento por código QR único sobre Tailscale privado — sin cuentas ni servidor central con tu código",
      },
      {
        en: "Full provider lineup (Claude Code, Codex, Antigravity, OpenCode incl. Nexus Auto, ZCode) & per-tool toggles",
        es: "Todos los proveedores (Claude Code, Codex, Antigravity, OpenCode incl. Nexus Auto, ZCode) y control por herramienta",
      },
    ],
  },
}

function SheetFace({
  plan,
  isHidden,
}: {
  readonly plan: PlanSpec
  readonly isHidden?: boolean
}) {
  const { t } = useLang()

  return (
    <div
      className="flex h-full w-full flex-col justify-between gap-6 p-7 sm:p-10"
      style={{ backgroundColor: plan.bg }}
      aria-hidden={isHidden}
    >
      <div className="flex items-start justify-between gap-4">
        <div>
          <p className="text-[22px] font-semibold leading-[1.2] tracking-[-0.025em] text-black sm:text-[28px]">
            {t(plan.titleEn, plan.titleEs)}
          </p>
          <p className="mt-1.5 font-mono text-[11px] font-medium uppercase tracking-[0.06em] text-black/55 sm:text-[12px]">
            {t(plan.subEn, plan.subEs)}
          </p>
        </div>
        <div className="shrink-0">
          <MangoFoldAvatar
            shape={plan.avatarShape}
            eyes={plan.avatarEyes}
            hoverEyes={plan.avatarHoverEyes}
            color={plan.avatarColor}
            size={68}
            seed={`pricing-${plan.id}`}
            interactive={!isHidden}
            ariaLabel={t(`${plan.titleEn} avatar`, `Avatar de ${plan.titleEs}`)}
          />
        </div>
      </div>

      <div className="flex flex-col gap-4">
        <div className="flex flex-wrap items-baseline gap-x-3 gap-y-1">
          <span className="text-[clamp(84px,11vw,154px)] font-medium leading-[0.84] tracking-[-0.045em] text-black tabular-nums">
            $0
          </span>
          <span className="text-[22px] font-semibold leading-[1.05] tracking-[-0.02em] text-black sm:text-[28px]">
            {t(plan.periodEn, plan.periodEs)}
          </span>
        </div>

        <p className="max-w-[40ch] text-[14.5px] leading-[1.5] text-black/78 sm:text-[15.5px]">
          {t(plan.summaryEn, plan.summaryEs)}
        </p>
      </div>
    </div>
  )
}

export function PricingSection() {
  const { t } = useLang()
  const reduced = usePrefersReducedMotion()
  const [mode, setMode] = useState<PlanMode>("macos")
  const [peelingPlan, setPeelingPlan] = useState<PlanMode | null>(null)
  const [peelActive, setPeelActive] = useState(false)
  const [peekHover, setPeekHover] = useState(false)
  const peelTimerRef = useRef<number | null>(null)
  const peelRafRef = useRef<number | null>(null)

  const clearPeelTimers = useCallback(() => {
    if (peelTimerRef.current !== null) {
      window.clearTimeout(peelTimerRef.current)
      peelTimerRef.current = null
    }
    if (peelRafRef.current !== null) {
      window.cancelAnimationFrame(peelRafRef.current)
      peelRafRef.current = null
    }
  }, [])

  useEffect(() => clearPeelTimers, [clearPeelTimers])

  const selectMode = useCallback(
    (next: PlanMode) => {
      if (next === mode) return
      clearPeelTimers()
      const departing = mode
      setMode(next)
      if (reduced) {
        setPeelingPlan(null)
        setPeelActive(false)
        return
      }
      setPeelingPlan(departing)
      setPeelActive(false)
      peelRafRef.current = window.requestAnimationFrame(() => {
        peelRafRef.current = window.requestAnimationFrame(() => {
          setPeelActive(true)
        })
      })
      peelTimerRef.current = window.setTimeout(() => {
        setPeelingPlan(null)
        setPeelActive(false)
        peelTimerRef.current = null
      }, 860)
    },
    [clearPeelTimers, mode, reduced],
  )

  const isLinux = mode === "linux"
  const activePlan = PLANS[mode]
  const showPeek = peekHover && !reduced && peelingPlan === null

  return (
    <section
      id="pricing"
      className="loopsii-grid-band relative z-[3] overflow-x-clip py-[calc(var(--spacing)*100)] max-[479px]:py-[calc(var(--spacing)*80)]"
    >
      <div className="loopsii-container mx-auto max-w-[2560px]">
        <div className="flex flex-col items-center text-center">
          <h2 className="loopsii-h2 max-w-[780px] text-balance text-black">
            {t("One Workspace. Everything included.", "Un Espacio. Todo incluido.")}
          </h2>

          <div
            className="mt-[calc(var(--spacing)*44)] flex flex-wrap items-center justify-center gap-[calc(var(--spacing)*18)] max-[1023px]:mt-[calc(var(--spacing)*32)] max-[479px]:mt-[calc(var(--spacing)*24)] max-[479px]:gap-[calc(var(--spacing)*10)]"
            onPointerEnter={() => {
              setPeekHover(true)
            }}
            onPointerLeave={() => {
              setPeekHover(false)
            }}
          >
            <button
              type="button"
              onClick={() => {
                selectMode("macos")
              }}
              aria-pressed={!isLinux}
              className={`cursor-pointer text-[clamp(17px,calc(30*var(--spacing)),34px)] font-semibold leading-[1.2] tracking-[-0.025em] text-black transition-opacity duration-300 ${
                !isLinux ? "opacity-100" : "opacity-45 hover:opacity-75"
              }`}
            >
              macOS Local
            </button>

            <button
              type="button"
              role="switch"
              aria-checked={isLinux}
              aria-label={t(
                "Switch between macOS Local and Linux + iPhone",
                "Cambiar entre macOS Local y Linux + iPhone",
              )}
              onClick={() => {
                selectMode(isLinux ? "macos" : "linux")
              }}
              className="relative h-[40px] w-[84px] shrink-0 cursor-pointer rounded-full border border-black bg-transparent max-[479px]:h-[30px] max-[479px]:w-[62px]"
            >
              <span
                aria-hidden="true"
                data-active={isLinux}
                className="pointer-events-none absolute top-[3px] left-[3px] size-[32px] translate-x-0 rounded-full bg-black data-[active=true]:translate-x-[44px] max-[479px]:size-[22px] max-[479px]:data-[active=true]:translate-x-[32px]"
                style={{
                  transition: reduced
                    ? "none"
                    : "transform 0.45s cubic-bezier(.3, 1.3, .4, 1)",
                }}
              />
            </button>

            <button
              type="button"
              onClick={() => {
                selectMode("linux")
              }}
              aria-pressed={isLinux}
              className={`cursor-pointer text-[clamp(17px,calc(30*var(--spacing)),34px)] font-semibold leading-[1.2] tracking-[-0.025em] text-black transition-opacity duration-300 ${
                isLinux ? "opacity-100" : "opacity-45 hover:opacity-75"
              }`}
            >
              Linux + iPhone
            </button>

            <span className="loopsii-note text-[#496949]">
              {t("100% self-hosted", "100% autoalojado")}
            </span>
          </div>
        </div>

        <div className="mx-auto mt-[calc(var(--spacing)*44)] w-full max-w-[1070px] max-[1023px]:mt-[calc(var(--spacing)*32)]">
          <div className="grid grid-cols-1 gap-[10px] lg:grid-cols-2 lg:gap-0">
            {/* Left tactile 3D paper-peel card */}
            <div className="relative min-h-[370px] w-full [perspective:1400px] sm:min-h-[430px] lg:min-h-[530px]">
              {/* Base active sheet */}
              <div
                className="relative h-full w-full overflow-hidden rounded-[24px] will-change-transform"
                style={{
                  transform:
                    peelingPlan !== null && !peelActive && !reduced
                      ? "scale(0.982)"
                      : "scale(1)",
                  transition: reduced ? "none" : "transform 0.65s cubic-bezier(0.22, 1, 0.36, 1)",
                }}
              >
                <SheetFace plan={activePlan} />

                {/* Subtle cast curl shadow on the incoming sheet */}
                <div
                  aria-hidden="true"
                  className="pointer-events-none absolute inset-0"
                  style={{
                    background:
                      "linear-gradient(135deg, rgba(0,0,0,0.22) 0%, rgba(0,0,0,0.06) 36%, transparent 64%)",
                    opacity:
                      peelingPlan !== null && !peelActive
                        ? 0.9
                        : showPeek
                          ? 0.24
                          : 0,
                    transition: reduced ? "none" : "opacity 0.55s ease-out",
                  }}
                />
              </div>

              {/* Peeling sheet layer (departing card OR subtle hover corner peek) */}
              {peelingPlan !== null ? (
                <div
                  aria-hidden="true"
                  className="pointer-events-none absolute inset-0 z-10 overflow-hidden rounded-[24px] shadow-[0_26px_60px_-20px_rgba(0,0,0,0.38)] will-change-transform"
                  style={{
                    transformOrigin: "top left",
                    backfaceVisibility: "hidden",
                    transform: peelActive
                      ? "translate3d(68%, -26%, 120px) rotate3d(0.42, -0.88, 0.16, 112deg) rotateZ(18deg)"
                      : "translate3d(0%, 0%, 0px) rotate3d(0.42, -0.88, 0.16, 0deg) rotateZ(0deg)",
                    opacity: peelActive ? 0 : 1,
                    transition:
                      "transform 0.82s cubic-bezier(0.55, 0.04, 0.22, 1), opacity 0.3s ease-out 0.52s",
                  }}
                >
                  <SheetFace plan={PLANS[peelingPlan]} isHidden />
                  {/* Dynamic diagonal paper highlight during peel */}
                  <div
                    className="pointer-events-none absolute inset-0"
                    style={{
                      background:
                        "linear-gradient(130deg, rgba(255,255,255,0.45) 0%, rgba(255,255,255,0.08) 28%, rgba(0,0,0,0.16) 72%, rgba(0,0,0,0.28) 100%)",
                      opacity: peelActive ? 0.9 : 0,
                      transition: "opacity 0.5s ease-out",
                    }}
                  />
                </div>
              ) : showPeek ? (
                <div
                  aria-hidden="true"
                  className="pointer-events-none absolute inset-0 z-10 overflow-hidden rounded-[24px] shadow-[0_14px_30px_-14px_rgba(0,0,0,0.28)]"
                  style={{
                    transformOrigin: "bottom right",
                    transform: "translate3d(1.5%, -1%, 14px) rotate3d(-0.35, 0.72, -0.1, 6deg)",
                    transition: "transform 0.45s cubic-bezier(0.22, 1, 0.36, 1)",
                  }}
                >
                  <SheetFace plan={activePlan} isHidden />
                </div>
              ) : null}
            </div>

            {/* Right crisp white included checklist card */}
            <div className="flex flex-col justify-between gap-8 rounded-[24px] bg-white p-7 sm:p-10 lg:min-h-[530px]">
              <div className="flex items-center justify-between gap-3">
                <h3 className="text-[22px] font-semibold leading-[1.2] tracking-[-0.025em] text-black sm:text-[28px]">
                  {t("What's included", "Qué incluye")}
                </h3>
                <span className="loopsii-label shrink-0 rounded-full border border-black/15 px-3 py-1.5 text-black/65">
                  v0.1.3
                </span>
              </div>

              <ul className="flex flex-col divide-y divide-black/15">
                {activePlan.items.map((item) => (
                  <li
                    key={item.en}
                    className="flex items-start gap-3.5 py-3.5 first:pt-0 last:pb-0 sm:py-4"
                  >
                    <span
                      aria-hidden="true"
                      className="mt-[0.58em] size-[6px] shrink-0 bg-black"
                    />
                    <span className="text-[14.5px] leading-[1.48] text-black/85 sm:text-[15.5px]">
                      {t(item.en, item.es)}
                    </span>
                  </li>
                ))}
              </ul>
            </div>
          </div>

          {/* Full-width primary Loopsii wipe button */}
          <div className="mt-[10px]">
            <LoopsiiButton
              variant="fullWidth"
              href={activePlan.ctaHref}
              external
            >
              {t(activePlan.ctaEn, activePlan.ctaEs)}
            </LoopsiiButton>
          </div>

          {/* Twin always-accessible quick-link row */}
          <div className="mt-5 flex flex-wrap items-center justify-center gap-x-6 gap-y-2 text-[14px] font-medium text-black/75">
            <a
              href={RELEASES_URL}
              target="_blank"
              rel="noopener noreferrer"
              className="underline decoration-black/25 underline-offset-4 transition-colors hover:text-black hover:decoration-black"
            >
              {t("Latest release (macOS / Linux)", "Última versión (macOS / Linux)")}
            </a>
            <span aria-hidden="true" className="text-black/25">
              ·
            </span>
            <a
              href={TESTFLIGHT_URL}
              target="_blank"
              rel="noopener noreferrer"
              className="underline decoration-black/25 underline-offset-4 transition-colors hover:text-black hover:decoration-black"
            >
              {t("Public iPhone TestFlight", "TestFlight público de iPhone")}
            </a>
            <span aria-hidden="true" className="text-black/25">
              ·
            </span>
            <a
              href={ALL_RELEASES_URL}
              target="_blank"
              rel="noopener noreferrer"
              className="underline decoration-black/25 underline-offset-4 transition-colors hover:text-black hover:decoration-black"
            >
              {t("All releases", "Todas las versiones")}
            </a>
            <span aria-hidden="true" className="text-black/25">
              ·
            </span>
            <a
              href={GITHUB_URL}
              target="_blank"
              rel="noopener noreferrer"
              className="underline decoration-black/25 underline-offset-4 transition-colors hover:text-black hover:decoration-black"
            >
              GitHub
            </a>
          </div>
        </div>
      </div>
    </section>
  )
}
