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
  readonly lane: TabLane
  readonly botName: string
  readonly shape: FoldShapeId
  readonly avatarColor: string
  readonly eyes: FoldEyesId
  readonly branch: string
  readonly lastMemory: LocalizedPair
}

// Exact Loopsii trapezoidal sloped-tab folder SVG paths (viewBox 0 0 910 337.825)
const PATH_LEFT_TAB =
  "M0 46.0195H3.23015C7.91154 46.0195 12.2296 43.4966 14.5282 39.4184L31.785 8.80147C34.8498 3.36386 40.6073 0 46.8491 0H234.149C240.39 0 246.148 3.36388 249.213 8.80148L266.469 39.4184C268.768 43.4966 273.086 46.0195 277.767 46.0195H910V337.825H0V46.0195Z"

const PATH_CENTER_TAB =
  "M0 46.0195H315.23C319.912 46.0195 324.23 43.4966 326.528 39.4184L343.785 8.8015C346.85 3.36389 352.607 0 358.849 0H546.149C552.39 0 558.148 3.36387 561.213 8.80147L578.469 39.4184C580.768 43.4966 585.086 46.0195 589.768 46.0195H910V337.825H455H0V46.0195Z"

const PATH_RIGHT_TAB =
  "M0 46.0195H625.23C629.912 46.0195 634.23 43.4966 636.528 39.4184L653.785 8.8015C656.85 3.36389 662.607 0 668.849 0H856.149C862.39 0 868.148 3.36387 871.213 8.80147L888.469 39.4184C890.768 43.4966 895.086 46.0195 899.768 46.0195H910V337.825H0V46.0195Z"

const FOLDER_SPECS: readonly ProjectFolderSpec[] = [
  {
    slug: "#mango-harness",
    bg: "#c4f041",
    lane: "right",
    botName: "Chief",
    shape: "pocket",
    avatarColor: "#f8c48d",
    eyes: "happy",
    branch: "feat/chief-worktrees",
    lastMemory: ["Memory · 2m ago", "Memoria · hace 2m"],
  },
  {
    slug: "#ios-app",
    bg: "#aac2aa",
    lane: "center",
    botName: "Kira",
    shape: "heart",
    avatarColor: "#f094d0",
    eyes: "wink",
    branch: "fix/en-es-parity",
    lastMemory: ["Memory · 9m ago", "Memoria · hace 9m"],
  },
  {
    slug: "#api-core",
    bg: "#bce6fa",
    lane: "left",
    botName: "Nori",
    shape: "escudo",
    avatarColor: "#a2e2bc",
    eyes: "focused",
    branch: "perf/ws-snapshot",
    lastMemory: ["Memory · 14m ago", "Memoria · hace 14m"],
  },
  {
    slug: "#growth-bot",
    bg: "#e0f661",
    lane: "right",
    botName: "Sol",
    shape: "slender",
    avatarColor: "#b494f0",
    eyes: "focused",
    branch: "main · daily-recap",
    lastMemory: ["Memory · 26m ago", "Memoria · hace 26m"],
  },
  {
    slug: "#journeys",
    bg: "#f3bd77",
    lane: "center",
    botName: "Luma",
    shape: "flower",
    avatarColor: "#f094d0",
    eyes: "calm",
    branch: "ui/capture-review",
    lastMemory: ["Memory · 41m ago", "Memoria · hace 41m"],
  },
  {
    slug: "#connectors",
    bg: "#9ec3d5",
    lane: "left",
    botName: "Vera",
    shape: "cloud",
    avatarColor: "#a3e0df",
    eyes: "curious",
    branch: "mcp/tool-toggles",
    lastMemory: ["Memory · 1h ago", "Memoria · hace 1h"],
  },
  {
    slug: "#docs",
    bg: "#c4f041",
    lane: "right",
    botName: "Mateo",
    shape: "star",
    avatarColor: "#8fb3f5",
    eyes: "happy",
    branch: "docs/daemon-guide",
    lastMemory: ["Memory · 2h ago", "Memoria · hace 2h"],
  },
  {
    slug: "#infra",
    bg: "#aac2aa",
    lane: "center",
    botName: "Beto",
    shape: "pocket",
    avatarColor: "#18181b",
    eyes: "calm",
    branch: "ci/release-bundle",
    lastMemory: ["Memory · 3h ago", "Memoria · hace 3h"],
  },
  {
    slug: "#web",
    bg: "#bce6fa",
    lane: "left",
    botName: "Tito",
    shape: "diamond",
    avatarColor: "#f29191",
    eyes: "excited",
    branch: "feat/folders-deck",
    lastMemory: ["Memory · 4m ago", "Memoria · hace 4m"],
  },
] as const

interface DeckFolderItem {
  readonly deckId: string
  readonly spec: ProjectFolderSpec
  readonly initialIndex: number
}

// 12-item deck ensures slot 0 (-140u) is completely above top edge and slot 11 (828u) is below 812u,
// so wrapping recycled folders happens 100% outside the overflow-hidden cabinet.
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

  // Offset rotates the stack infinitely without remounting nodes or breaking painter's order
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

  const handleTogglePin = useCallback((slug: string) => {
    setPinnedId((prev) => (prev === slug ? null : slug))
  }, [])

  // Compute each folder's current visual slot (0 = top-most offscreen, DECK_SIZE-1 = bottom-most offscreen)
  const activeSlot = activeId
    ? (() => {
        const idx = DECK_ITEMS.findIndex((item) => item.deckId === activeId)
        return idx >= 0 ? (idx - rotation + DECK_SIZE) % DECK_SIZE : -1
      })()
    : -1

  return (
    <section
      id="folders"
      className="relative z-2 py-[var(--section)]"
      style={{
        paddingInline: "var(--cont)",
      }}
    >
      <div className="mx-auto flex max-w-[1530px] flex-col items-stretch gap-[clamp(14px,calc(20*var(--spacing)),22px)] lg:flex-row">
        {/* Left CTA Card */}
        <div className="flex flex-1 flex-col justify-between gap-12 rounded-[20px] bg-white p-7 sm:p-9 lg:rounded-[20px] lg:p-[clamp(28px,calc(38*var(--spacing)),44px)]">
          <div>
            <p className="loopsii-note mb-3 text-black/50">
              {t("Organized by #project", "Organizado por #proyecto")}
            </p>
            <h2 className="loopsii-h2 max-w-[440px] text-black">
              {t("Go back to shipping", "Vuelve a construir")}
            </h2>
          </div>

          <div className="flex flex-col items-start gap-7">
            <p className="max-w-[470px] text-[clamp(17px,calc(23*var(--spacing)),25px)] font-medium leading-[1.38] tracking-[-0.025em] text-black/75">
              {t(
                "Every #project folder keeps isolated git worktrees, workspace rules, distilled memories, and dedicated bots in one place automatically.",
                "Cada carpeta #proyecto mantiene worktrees de git aislados, reglas, memorias destiladas y bots dedicados en un solo lugar automáticamente.",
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
                className="group inline-flex items-center gap-2 rounded-full border border-black/15 px-5 py-3 text-[14px] font-medium tracking-[-0.01em] text-black transition-colors hover:border-black hover:bg-black/[0.03]"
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

            <p className="font-mono text-[11px] uppercase tracking-[0.06em] text-black/45">
              {t("macOS Apple Silicon DMG · Linux x86_64 · iOS", "DMG macOS Apple Silicon · Linux x86_64 · iOS")}
            </p>
          </div>
        </div>

        {/* Right Infinite Folder Cabinet */}
        <div
          ref={cabinetRef}
          className="relative aspect-[910/812] w-full shrink-0 overflow-hidden rounded-[20px] bg-white lg:w-[58%] lg:max-w-[910px]"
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
                  {/* Exact Loopsii trapezoidal folder silhouette */}
                  <svg
                    viewBox="0 0 910 337.825"
                    className="pointer-events-none block h-full w-full"
                    aria-hidden="true"
                  >
                    <path d={lanePath(folder.lane)} fill={folder.bg} />
                  </svg>

                  {/* Interactive tab trigger with animated peeking MangoFoldAvatar */}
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
                    className="absolute top-0 flex cursor-pointer items-center gap-2 border-0 bg-transparent px-2 text-left outline-none focus-visible:ring-2 focus-visible:ring-black"
                    style={{
                      left: laneLabelLeftPct(folder.lane),
                      width: "27%",
                      height: "calc(46 * var(--u))",
                    }}
                  >
                    <span className="shrink-0 -translate-y-0.5 rounded-full bg-white/75 p-0.5 shadow-[0_1px_4px_rgba(0,0,0,0.08)]">
                      <MangoFoldAvatar
                        shape={folder.shape}
                        color={folder.avatarColor}
                        eyes={isOpen ? "excited" : folder.eyes}
                        hoverEyes="excited"
                        size={22}
                        seed={`folder-${deckId}`}
                        animated={inView && !reduced}
                      />
                    </span>
                    <span className="truncate font-mono text-[clamp(10px,calc(18*var(--u)),16px)] font-semibold tracking-[-0.02em] text-black">
                      {folder.slug}
                    </span>
                  </button>

                  {/* Folder pocket info revealed cleanly when pushed open on hover/click */}
                  <div
                    className="pointer-events-none absolute inset-x-0 flex flex-wrap items-center justify-between gap-2 px-[calc(30*var(--u))] transition-opacity duration-300"
                    style={{
                      top: "calc(58 * var(--u))",
                      opacity: isOpen ? 1 : 0.72,
                    }}
                  >
                    <div className="flex min-w-0 items-center gap-2.5">
                      <span className="inline-flex items-center gap-1.5 rounded-full bg-white/65 px-2.5 py-0.5 font-mono text-[clamp(9px,calc(13*var(--u)),12px)] font-medium text-black">
                        <span className="h-1.5 w-1.5 rounded-full bg-black" />
                        {folder.branch}
                      </span>
                      <span className="text-[clamp(10px,calc(14*var(--u)),13px)] font-medium text-black/80">
                        @{folder.botName}
                      </span>
                    </div>
                    <span className="font-mono text-[clamp(9px,calc(13*var(--u)),12px)] text-black/70">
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
