import { useCallback, useEffect, useRef, useState } from "react"
import { MangoFoldAvatar, type FoldEyesId, type FoldShapeId } from "@/components/avatars"
import { LoopsiiButton } from "@/components/ui/LoopsiiButton"
import { RELEASES_URL, TESTFLIGHT_URL } from "@/data/links"
import { useLang } from "@/i18n/lang"
import { useInView, usePrefersReducedMotion } from "@/lib/motion"

type LocalizedPair = readonly [en: string, es: string]
type TabLane = "left" | "center" | "right"

interface ProjectFolderSpec {
  readonly slug: string
  readonly bg: string
  readonly dark: boolean
  readonly lane: TabLane
  readonly botName: string
  readonly shape: FoldShapeId
  readonly avatarColor: string
  readonly eyes: FoldEyesId
  readonly schedule: LocalizedPair
  readonly lastMemory: LocalizedPair
}

// Trapezoidal sloped-tab folder SVG paths (viewBox 0 0 910 337.825)
const PATH_LEFT_TAB =
  "M0 46.0195H3.23015C7.91154 46.0195 12.2296 43.4966 14.5282 39.4184L31.785 8.80147C34.8498 3.36386 40.6073 0 46.8491 0H234.149C240.39 0 246.148 3.36388 249.213 8.80148L266.469 39.4184C268.768 43.4966 273.086 46.0195 277.767 46.0195H910V337.825H0V46.0195Z"

const PATH_CENTER_TAB =
  "M0 46.0195H315.23C319.912 46.0195 324.23 43.4966 326.528 39.4184L343.785 8.8015C346.85 3.36389 352.607 0 358.849 0H546.149C552.39 0 558.148 3.36387 561.213 8.80147L578.469 39.4184C580.768 43.4966 585.086 46.0195 589.768 46.0195H910V337.825H455H0V46.0195Z"

const PATH_RIGHT_TAB =
  "M0 46.0195H625.23C629.912 46.0195 634.23 43.4966 636.528 39.4184L653.785 8.8015C656.85 3.36389 662.607 0 668.849 0H856.149C862.39 0 868.148 3.36387 871.213 8.80147L888.469 39.4184C890.768 43.4966 895.086 46.0195 899.768 46.0195H910V337.825H0V46.0195Z"

// Strict Nougat monochrome neutrals; only the floating Fold avatars carry color
const FOLDER_SPECS: readonly ProjectFolderSpec[] = [
  {
    slug: "#mango-harness",
    bg: "#1c1c1e",
    dark: true,
    lane: "right",
    botName: "Sol",
    shape: "slender",
    avatarColor: "#b494f0",
    eyes: "happy",
    schedule: ["09:00 recap", "09:00 resumen"],
    lastMemory: ["Memory · 2m ago", "Memoria · hace 2m"],
  },
  {
    slug: "#ios-app",
    bg: "#f5f5f3",
    dark: false,
    lane: "center",
    botName: "Kira",
    shape: "heart",
    avatarColor: "#f094d0",
    eyes: "wink",
    schedule: ["EN/ES check", "Revisión EN/ES"],
    lastMemory: ["Memory · 9m ago", "Memoria · hace 9m"],
  },
  {
    slug: "#api-core",
    bg: "#dcdcd9",
    dark: false,
    lane: "left",
    botName: "Nori",
    shape: "escudo",
    avatarColor: "#a2e2bc",
    eyes: "focused",
    schedule: ["14:00 triage", "14:00 triaje"],
    lastMemory: ["Memory · 14m ago", "Memoria · hace 14m"],
  },
  {
    slug: "#growth",
    bg: "#ffffff",
    dark: false,
    lane: "right",
    botName: "Vera",
    shape: "cloud",
    avatarColor: "#a3e0df",
    eyes: "curious",
    schedule: ["Fri digest", "Resumen Vie"],
    lastMemory: ["Memory · 26m ago", "Memoria · hace 26m"],
  },
  {
    slug: "#journeys",
    bg: "#ebebea",
    dark: false,
    lane: "center",
    botName: "Luma",
    shape: "flower",
    avatarColor: "#f094d0",
    eyes: "calm",
    schedule: ["UI captures", "Capturas UI"],
    lastMemory: ["Memory · 41m ago", "Memoria · hace 41m"],
  },
  {
    slug: "#connectors",
    bg: "#1c1c1e",
    dark: true,
    lane: "left",
    botName: "Mateo",
    shape: "star",
    avatarColor: "#8fb3f5",
    eyes: "happy",
    schedule: ["MCP sync", "Sync MCP"],
    lastMemory: ["Memory · 1h ago", "Memoria · hace 1h"],
  },
  {
    slug: "#docs",
    bg: "#f5f5f3",
    dark: false,
    lane: "right",
    botName: "Sora",
    shape: "petal",
    avatarColor: "#91dcf2",
    eyes: "focused",
    schedule: ["Daily notes", "Notas diarias"],
    lastMemory: ["Memory · 2h ago", "Memoria · hace 2h"],
  },
  {
    slug: "#infra",
    bg: "#dcdcd9",
    dark: false,
    lane: "center",
    botName: "Beto",
    shape: "pocket",
    avatarColor: "#f8c48d",
    eyes: "calm",
    schedule: ["Release gate", "Gate release"],
    lastMemory: ["Memory · 3h ago", "Memoria · hace 3h"],
  },
  {
    slug: "#web",
    bg: "#ebebea",
    dark: false,
    lane: "left",
    botName: "Tito",
    shape: "diamond",
    avatarColor: "#f29191",
    eyes: "excited",
    schedule: ["Deploy ping", "Ping deploy"],
    lastMemory: ["Memory · 4m ago", "Memoria · hace 4m"],
  },
] as const

interface DeckFolderItem {
  readonly deckId: string
  readonly spec: ProjectFolderSpec
  readonly initialIndex: number
}

// 12-item deck keeps slot 0 (-140u) above top edge and slot 11 (828u) below 812u,
// so recycling wraps outside the overflow-hidden cabinet.
const DECK_SIZE = 12
const STACK_PITCH_UNITS = 88
const BASE_OFFSET_UNITS = -140

const DECK_ITEMS: readonly DeckFolderItem[] = Array.from({ length: DECK_SIZE }, (_, i) => {
  const spec = FOLDER_SPECS[i % FOLDER_SPECS.length]
  if (!spec) {
    throw new Error("Missing folder spec")
  }
  return {
    deckId: `${spec.slug}-${String(i)}`,
    spec,
    initialIndex: i,
  }
})

function lanePath(lane: TabLane): string {
  if (lane === "center") return PATH_CENTER_TAB
  if (lane === "right") return PATH_RIGHT_TAB
  return PATH_LEFT_TAB
}

function laneLabelLeftPct(lane: TabLane): string {
  if (lane === "center") return "36.2%"
  if (lane === "right") return "70.3%"
  return "2.2%"
}

export function FoldersSection() {
  const { lang, t } = useLang()
  const reduced = usePrefersReducedMotion()
  const cabinetRef = useRef<HTMLDivElement>(null)
  const inView = useInView(cabinetRef, "100px 0px")

  const [rotation, setRotation] = useState(0)
  const [hoveredId, setHoveredId] = useState<string | null>(null)
  const [pinnedId, setPinnedId] = useState<string | null>(null)

  const activeId = pinnedId ?? hoveredId

  useEffect(() => {
    if (!inView || reduced || hoveredId !== null || pinnedId !== null) return
    const timer = window.setInterval(() => {
      setRotation((prev) => (prev + 1) % DECK_SIZE)
    }, 2400)
    return () => {
      window.clearInterval(timer)
    }
  }, [inView, reduced, hoveredId, pinnedId])

  const handleTogglePin = useCallback((deckId: string) => {
    setPinnedId((prev) => (prev === deckId ? null : deckId))
  }, [])

  const activeSlot = activeId
    ? (() => {
        const idx = DECK_ITEMS.findIndex((item) => item.deckId === activeId)
        return idx >= 0 ? (idx - rotation + DECK_SIZE) % DECK_SIZE : -1
      })()
    : -1

  return (
    <section
      id="folders"
      className="relative z-2 bg-[#f5f5f3] py-[var(--section)]"
      style={{
        paddingInline: "var(--cont)",
      }}
    >
      <div className="mx-auto flex max-w-[1530px] flex-col items-stretch gap-[clamp(14px,calc(20*var(--u)),22px)] lg:flex-row">
        {/* Left monochrome CTA Card */}
        <div className="flex flex-1 flex-col justify-between gap-12 rounded-[24px] border border-[#e5e5e5] bg-[#ffffff] p-7 sm:p-9 lg:p-[clamp(28px,calc(38*var(--u)),44px)]">
          <div>
            <p className="loopsii-note mb-3 text-[#6e6e73]">
              {t("Organized by #project", "Organizado por #proyecto")}
            </p>
            <h2 className="loopsii-h2 max-w-[460px] text-[#1c1c1e]">
              {t("Every #project, run by your bots.", "Cada #proyecto, operado por tus bots.")}
            </h2>
          </div>

          <div className="flex flex-col items-start gap-7">
            <p className="max-w-[470px] text-[clamp(17px,calc(22*var(--u)),24px)] font-medium leading-[1.38] tracking-[-0.025em] text-[#6e6e73]">
              {t(
                "Dedicated bots, nested groups, per-bot memories, recurring schedules, and workspace rules stay organized inside every #project automatically.",
                "Bots dedicados, grupos anidados, memorias por bot, horarios recurrentes y reglas del espacio se mantienen organizados en cada #proyecto automáticamente.",
              )}
            </p>

            <div className="flex flex-wrap items-center gap-4">
              <LoopsiiButton href={RELEASES_URL} external>
                {t("Download Latest Release", "Descargar última versión")}
              </LoopsiiButton>

              <a
                href={TESTFLIGHT_URL}
                target="_blank"
                rel="noopener noreferrer"
                className="group inline-flex items-center gap-2 rounded-full border border-[#d4d4d4] bg-[#ffffff] px-5 py-3 text-[14px] font-medium tracking-[-0.01em] text-[#1c1c1e] transition-colors hover:border-[#1c1c1e] hover:bg-[#f5f5f3]"
              >
                <span>{t("iPhone TestFlight", "TestFlight para iPhone")}</span>
                <svg
                  width="14"
                  height="14"
                  viewBox="0 0 14 14"
                  fill="none"
                  aria-hidden="true"
                  className="transition-transform duration-300 group-hover:translate-x-0.5 group-hover:-translate-y-0.5"
                >
                  <path
                    d="M3.5 10.5L10.5 3.5M10.5 3.5H5M10.5 3.5V9"
                    stroke="currentColor"
                    strokeWidth="1.6"
                    strokeLinecap="round"
                    strokeLinejoin="round"
                  />
                </svg>
              </a>
            </div>

            <p className="font-mono text-[11px] uppercase tracking-[0.06em] text-[#8e8e93]">
              {t("macOS Apple Silicon DMG · Linux x86_64 · iOS", "DMG macOS Apple Silicon · Linux x86_64 · iOS")}
            </p>
          </div>
        </div>

        {/* Right Infinite Monochrome Folder Cabinet */}
        <div
          ref={cabinetRef}
          className="relative aspect-[910/812] w-full shrink-0 overflow-hidden rounded-[24px] border border-[#e5e5e5] bg-[#ffffff] lg:w-[58%] lg:max-w-[910px]"
          style={{ containerType: "inline-size" }}
          onMouseLeave={() => {
            setHoveredId(null)
          }}
        >
          <div
            className="absolute inset-0"
            style={{
              ["--u" as string]: "calc(100cqw / 910)",
            }}
          >
            {DECK_ITEMS.map(({ deckId, spec: folder, initialIndex }) => {
              const slot = (initialIndex - rotation + DECK_SIZE) % DECK_SIZE
              const isOpen = activeId === deckId
              const isBelowActive = activeSlot >= 0 && slot > activeSlot
              const topUnits = BASE_OFFSET_UNITS + slot * STACK_PITCH_UNITS
              const wrapping = slot === DECK_SIZE - 1 && hoveredId === null && pinnedId === null

              return (
                <div
                  key={deckId}
                  className="absolute left-0 top-0 w-full will-change-transform"
                  style={{
                    height: "calc(338 * var(--u))",
                    zIndex: slot + 1,
                    transform: isBelowActive
                      ? `translate3d(0, calc(${String(topUnits)} * var(--u)), 0) translate3d(0, 56px, 0)`
                      : `translate3d(0, calc(${String(topUnits)} * var(--u)), 0)`,
                    transition: wrapping
                      ? "transform 0.01ms linear"
                      : "transform 560ms cubic-bezier(0.22, 1, 0.36, 1)",
                  }}
                >
                  {/* Trapezoidal sloped-tab monochrome SVG silhouette */}
                  <svg
                    viewBox="0 0 910 337.825"
                    className="pointer-events-none block h-full w-full"
                    aria-hidden="true"
                  >
                    <path
                      d={lanePath(folder.lane)}
                      fill={folder.bg}
                      stroke="rgba(28,28,30,0.14)"
                      strokeWidth="1.5"
                    />
                  </svg>

                  {/* Interactive tab trigger — Fold avatar floats directly on folder tab */}
                  <button
                    type="button"
                    aria-expanded={isOpen}
                    onMouseEnter={() => {
                      setHoveredId(deckId)
                    }}
                    onFocus={() => {
                      setHoveredId(deckId)
                    }}
                    onBlur={() => {
                      setHoveredId((prev) => (prev === deckId ? null : prev))
                    }}
                    onClick={() => {
                      handleTogglePin(deckId)
                    }}
                    className={[
                      "absolute top-0 flex cursor-pointer items-center gap-2 border-0 bg-transparent px-2 text-left outline-none focus-visible:ring-2",
                      folder.dark ? "focus-visible:ring-[#ffffff]" : "focus-visible:ring-[#1c1c1e]",
                    ].join(" ")}
                    style={{
                      left: laneLabelLeftPct(folder.lane),
                      width: "27%",
                      height: "calc(46 * var(--u))",
                    }}
                  >
                    <MangoFoldAvatar
                      shape={folder.shape}
                      color={folder.avatarColor}
                      eyes={isOpen ? "excited" : folder.eyes}
                      hoverEyes="excited"
                      size={22}
                      seed={`folder-${deckId}`}
                      animated={inView && !reduced}
                      className="-translate-y-0.5"
                    />
                    <span
                      className="truncate font-mono text-[clamp(10px,calc(18*var(--u)),16px)] font-semibold tracking-[-0.02em]"
                      style={{ color: folder.dark ? "#ffffff" : "#1c1c1e" }}
                    >
                      {folder.slug}
                    </span>
                  </button>

                  {/* Folder pocket metadata revealed cleanly on hover/click */}
                  <div
                    className="pointer-events-none absolute inset-x-0 flex flex-wrap items-center justify-between gap-2 px-[calc(30*var(--u))] transition-opacity duration-300"
                    style={{
                      top: "calc(58 * var(--u))",
                      opacity: isOpen ? 1 : 0.78,
                    }}
                  >
                    <div className="flex min-w-0 items-center gap-2.5">
                      <span
                        className="inline-flex items-center gap-1.5 rounded-full border px-2.5 py-0.5 font-mono text-[clamp(9px,calc(13*var(--u)),12px)] font-medium"
                        style={
                          folder.dark
                            ? { borderColor: "#3a3a3c", color: "#ededeb" }
                            : { borderColor: "#d4d4d4", color: "#1c1c1e" }
                        }
                      >
                        <span
                          className="h-1.5 w-1.5 rounded-full"
                          style={{ backgroundColor: folder.dark ? "#ffffff" : "#1c1c1e" }}
                          aria-hidden="true"
                        />
                        {lang === "es" ? folder.schedule[1] : folder.schedule[0]}
                      </span>
                      <span
                        className="text-[clamp(10px,calc(14*var(--u)),13px)] font-medium"
                        style={{ color: folder.dark ? "#d4d4d4" : "#3a3a3c" }}
                      >
                        @{folder.botName}
                      </span>
                    </div>
                    <span
                      className="font-mono text-[clamp(9px,calc(13*var(--u)),12px)]"
                      style={{ color: folder.dark ? "#8e8e93" : "#6e6e73" }}
                    >
                      {lang === "es" ? folder.lastMemory[1] : folder.lastMemory[0]}
                      {pinnedId === deckId ? ` · ${t("Pinned", "Fijada")}` : ""}
                    </span>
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
