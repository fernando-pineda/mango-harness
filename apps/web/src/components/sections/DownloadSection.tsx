import { useCallback, useEffect, useMemo, useRef, useState } from "react"
import {
  computeFoldPose,
  drawFoldAvatar,
  FOLD_EYES,
  FOLD_SHAPES,
  FOLD_SWATCHES,
  MangoFoldAvatar,
  type FoldEyesId,
  type FoldShapeId,
} from "@/components/avatars"
import { LoopsiiButton } from "@/components/ui/LoopsiiButton"
import { ALL_RELEASES_URL, DOCS_URL, GITHUB_URL, RELEASES_URL, TESTFLIGHT_URL } from "@/data/links"
import { useLang } from "@/i18n/lang"
import { useInView, usePrefersReducedMotion } from "@/lib/motion"

type PlatformMode = "macos" | "linux"

interface PlatformSpec {
  readonly id: PlatformMode
  readonly dark: boolean
  readonly titleEn: string
  readonly titleEs: string
  readonly subtitleEn: string
  readonly subtitleEs: string
  readonly avatarShape: FoldShapeId
  readonly avatarEyes: FoldEyesId
  readonly avatarHoverEyes: FoldEyesId
  readonly avatarColor: string
  readonly snippetCommentEn: string
  readonly snippetCommentEs: string
  readonly items: readonly { readonly en: string; readonly es: string }[]
}

const PLATFORMS: Record<PlatformMode, PlatformSpec> = {
  macos: {
    id: "macos",
    dark: true,
    titleEn: "macOS Apple Silicon .dmg",
    titleEs: "macOS Apple Silicon .dmg",
    subtitleEn: "Signed & notarized · bundled local mango-harnessd",
    subtitleEs: "Firmado y notarizado · mango-harnessd local incluido",
    avatarShape: "pocket",
    avatarEyes: "happy",
    avatarHoverEyes: "excited",
    avatarColor: "#f8c48d",
    snippetCommentEn: "# macOS local daemon + iPhone pairing",
    snippetCommentEs: "# daemon local en macOS + emparejar iPhone",
    items: [
      {
        en: "Bundled local mango-harnessd, mh CLI & mcpjungle inside Mango Harness.app",
        es: "mango-harnessd local, CLI mh y mcpjungle integrados en Mango Harness.app",
      },
      {
        en: "Persistent bots, top-3 pinned grid & nested bot groups auto-sorted by activity",
        es: "Bots persistentes, top 3 fijados y grupos anidados ordenados por actividad",
      },
      {
        en: "Per-bot watchers & recurring schedules (interval, daily, weekly, monthly)",
        es: "Watchers por bot y horarios recurrentes (intervalo, diario, semanal, mensual)",
      },
      {
        en: "UI Journeys (Light & Dark) & 24px floating deployed-agent drawer",
        es: "Journeys UI (Claro y Oscuro) y cajón flotante de agentes de 24px",
      },
      {
        en: "Tailscale one-time QR pairing for the native SwiftUI iPhone companion",
        es: "Emparejamiento QR único por Tailscale para la app nativa SwiftUI de iPhone",
      },
    ],
  },
  linux: {
    id: "linux",
    dark: false,
    titleEn: "Linux + iPhone TestFlight",
    titleEs: "Linux + iPhone TestFlight",
    subtitleEn: "mango-harnessd + voxl · native SwiftUI companion",
    subtitleEs: "mango-harnessd + voxl · companion nativo SwiftUI",
    avatarShape: "cloud",
    avatarEyes: "curious",
    avatarHoverEyes: "happy",
    avatarColor: "#91dcf2",
    snippetCommentEn: "# Linux x86_64 daemon + iPhone pairing",
    snippetCommentEs: "# daemon Linux x86_64 + emparejar iPhone",
    items: [
      {
        en: "Linux mango-harnessd daemon, Rune desktop app & signed lockstep auto-updates",
        es: "Daemon mango-harnessd en Linux, app Rune y actualizaciones firmadas en bloque",
      },
      {
        en: "Persistent bots, nested bot groups & live sleeping/working Fold avatars",
        es: "Bots persistentes, grupos anidados y avatares Fold activos o en reposo",
      },
      {
        en: "Per-bot watchers & recurring schedules synced over real-time WebSockets",
        es: "Watchers por bot y horarios recurrentes sincronizados por WebSocket",
      },
      {
        en: "UI Journeys, voxl H.264 browser streaming & floating deployed-agent drawer",
        es: "Journeys UI, streaming H.264 voxl y cajón flotante de agentes desplegados",
      },
      {
        en: "Tailscale one-time QR pairing with public TestFlight push alerts",
        es: "Emparejamiento QR único por Tailscale con alertas push desde TestFlight",
      },
    ],
  },
}

interface AvatarBody {
  x: number
  y: number
  vx: number
  vy: number
  radius: number
  angle: number
  va: number
  shape: FoldShapeId
  eyes: FoldEyesId
  color: string
  seedOffset: number
}

const TARGET_TESTS = 1525
const COUNT_DURATION_MS = 1400
const DIAL_RIM = 0.452
const AVATAR_COUNT = 16

const CLOCK_TICKS = Array.from({ length: 60 }, (_, i) => {
  const angleDeg = i * 6
  const isHour = i % 5 === 0
  const rad = ((angleDeg - 90) * Math.PI) / 180
  const outer = 48.8
  const inner = isHour ? 45.6 : 47.4
  return {
    i,
    isHour,
    x1: 50 + Math.cos(rad) * outer,
    y1: 50 + Math.sin(rad) * outer,
    x2: 50 + Math.cos(rad) * inner,
    y2: 50 + Math.sin(rad) * inner,
  }
})

const CAST_EYES: readonly FoldEyesId[] = [
  "happy",
  "curious",
  "excited",
  "wink",
  "focused",
  "calm",
  "thinking",
  "shook",
  "shy",
  "happy",
  "curious",
  "wink",
  "focused",
  "excited",
  "calm",
  "neutral",
]

function createBodies(): AvatarBody[] {
  const list: AvatarBody[] = []
  for (let i = 0; i < AVATAR_COUNT; i += 1) {
    const row = Math.floor(i / 4)
    const col = i % 4
    const shape = FOLD_SHAPES[i % FOLD_SHAPES.length] ?? "pocket"
    const swatch = FOLD_SWATCHES[i % FOLD_SWATCHES.length]
    const eyes = CAST_EYES[i] ?? FOLD_EYES[i % FOLD_EYES.length] ?? "neutral"
    const jitterX = ((i * 37) % 11) * 0.008 - 0.04
    const jitterY = ((i * 53) % 7) * 0.006 - 0.018
    const radius = 0.068 + (i % 3) * 0.005
    list.push({
      x: (col - 1.5) * 0.145 + jitterX,
      y: 0.04 + row * 0.095 + jitterY,
      vx: (((i * 29) % 9) - 4) * 0.025,
      vy: 0,
      radius,
      angle: (((i * 19) % 13) - 6) * 0.045,
      va: 0,
      shape,
      eyes,
      color: swatch?.hex ?? "#f8c48d",
      seedOffset: i * 1.37 + 0.4,
    })
  }
  return list
}

function getStaticBodies(): AvatarBody[] {
  const bodies = createBodies()
  const slots: readonly (readonly [number, number])[] = [
    [-0.29, 0.2], [-0.15, 0.27], [0, 0.3], [0.15, 0.27], [0.29, 0.2],
    [-0.22, 0.12], [-0.075, 0.155], [0.075, 0.155], [0.22, 0.12],
    [-0.31, 0.04], [-0.15, 0.02], [0, 0.02], [0.15, 0.02], [0.31, 0.04],
    [-0.1, -0.11], [0.1, -0.11],
  ]
  bodies.forEach((b, idx) => {
    const pt = slots[idx]
    if (pt) {
      b.x = pt[0]
      b.y = pt[1]
      b.angle = (idx % 2 === 0 ? -1 : 1) * 0.06
    }
  })
  return bodies
}

function PlatformCardFace({
  spec,
  copied,
  onCopy,
  isHidden,
}: {
  readonly spec: PlatformSpec
  readonly copied: boolean
  readonly onCopy: () => void
  readonly isHidden?: boolean
}) {
  const { t } = useLang()
  const isDark = spec.dark
  const snippet = useMemo(
    () => `${t(spec.snippetCommentEn, spec.snippetCommentEs)}\nmh status\nmh pair --qr`,
    [spec.snippetCommentEn, spec.snippetCommentEs, t],
  )

  return (
    <div
      className={
        isDark
          ? "flex h-full w-full flex-col justify-between gap-7 rounded-[24px] bg-[#1c1c1e] p-7 text-white sm:p-9"
          : "flex h-full w-full flex-col justify-between gap-7 rounded-[24px] border border-[#e5e5e5] bg-white p-7 text-[#1c1c1e] sm:p-9"
      }
      aria-hidden={isHidden}
    >
      {/* Header row with $0 / self-hosted, platform subtitle, and floating colorful Fold avatar */}
      <div className="flex items-start justify-between gap-4">
        <div className="min-w-0">
          <div className="flex flex-wrap items-baseline gap-x-2.5 gap-y-1">
            <span
              className={
                isDark
                  ? "font-display text-[clamp(44px,5.2vw,68px)] font-medium leading-[0.9] tracking-[-0.04em] text-white tabular-nums"
                  : "font-display text-[clamp(44px,5.2vw,68px)] font-medium leading-[0.9] tracking-[-0.04em] text-[#1c1c1e] tabular-nums"
              }
            >
              $0
            </span>
            <span
              className={
                isDark
                  ? "font-display text-[clamp(17px,1.6vw,21px)] font-medium tracking-[-0.02em] text-white/75"
                  : "font-display text-[clamp(17px,1.6vw,21px)] font-medium tracking-[-0.02em] text-[#6e6e73]"
              }
            >
              {t("/ self-hosted", "/ autoalojado")}
            </span>
          </div>
          <p
            className={
              isDark
                ? "mt-3 text-[16px] font-medium tracking-[-0.015em] text-white sm:text-[17px]"
                : "mt-3 text-[16px] font-medium tracking-[-0.015em] text-[#1c1c1e] sm:text-[17px]"
            }
          >
            {t(spec.titleEn, spec.titleEs)}
          </p>
          <p
            className={
              isDark
                ? "mt-1 font-mono text-[11px] uppercase tracking-[0.06em] text-[#8e8e93]"
                : "mt-1 font-mono text-[11px] uppercase tracking-[0.06em] text-[#6e6e73]"
            }
          >
            {t(spec.subtitleEn, spec.subtitleEs)}
          </p>
        </div>

        <MangoFoldAvatar
          shape={spec.avatarShape}
          eyes={spec.avatarEyes}
          hoverEyes={spec.avatarHoverEyes}
          color={spec.avatarColor}
          size={68}
          seed={`download-${spec.id}`}
          interactive={!isHidden}
          ariaLabel={t(`${spec.titleEn} avatar`, `Avatar de ${spec.titleEs}`)}
        />
      </div>

      {/* 5 crisp divided Bots-only v2 checklist rows */}
      <ul
        className={
          isDark
            ? "m-0 flex list-none flex-col divide-y divide-white/12 p-0"
            : "m-0 flex list-none flex-col divide-y divide-[#e5e5e5] p-0"
        }
      >
        {spec.items.map((item) => (
          <li key={item.en} className="flex items-start gap-3.5 py-3 first:pt-0 last:pb-0">
            <span
              aria-hidden="true"
              className={
                isDark
                  ? "mt-[0.55em] size-[5px] shrink-0 bg-white"
                  : "mt-[0.55em] size-[5px] shrink-0 bg-[#1c1c1e]"
              }
            />
            <span
              className={
                isDark
                  ? "text-[14px] leading-[1.45] text-white/85 sm:text-[14.5px]"
                  : "text-[14px] leading-[1.45] text-[#3a3a3c] sm:text-[14.5px]"
              }
            >
              {t(item.en, item.es)}
            </span>
          </li>
        ))}
      </ul>

      {/* Copyable monochrome Geist Mono quick-start snippet */}
      <div
        className={
          isDark
            ? "overflow-hidden rounded-[16px] border border-white/12 bg-white/[0.05] p-4"
            : "overflow-hidden rounded-[16px] border border-[#e5e5e5] bg-[#f5f5f3] p-4"
        }
      >
        <div className="mb-2 flex items-center justify-between gap-3">
          <span
            className={
              isDark
                ? "loopsii-label text-[#8e8e93]"
                : "loopsii-label text-[#6e6e73]"
            }
          >
            {t("Quick start CLI", "CLI inicio rápido")}
          </span>
          <button
            type="button"
            tabIndex={isHidden ? -1 : undefined}
            onClick={onCopy}
            className={
              isDark
                ? "cursor-pointer rounded-full border border-white/20 bg-transparent px-3 py-1 font-mono text-[11px] font-medium text-white transition-colors hover:bg-white hover:text-[#1c1c1e]"
                : "cursor-pointer rounded-full border border-[#d4d4d4] bg-white px-3 py-1 font-mono text-[11px] font-medium text-[#1c1c1e] transition-colors hover:bg-[#1c1c1e] hover:text-white"
            }
          >
            {copied ? t("Copied", "Copiado") : t("Copy", "Copiar")}
          </button>
        </div>
        <pre
          className={
            isDark
              ? "m-0 overflow-x-auto font-mono text-[12px] leading-[1.6] text-white/90 sm:text-[12.5px]"
              : "m-0 overflow-x-auto font-mono text-[12px] leading-[1.6] text-[#1c1c1e] sm:text-[12.5px]"
          }
        >
          <code>{snippet}</code>
        </pre>
      </div>

      {/* Both prominent monochrome CTAs + quick links */}
      <div className="flex flex-col gap-4">
        <div className="flex flex-wrap items-center gap-3">
          <LoopsiiButton
            href={RELEASES_URL}
            external
            variant={isDark ? "onDark" : "default"}
            size="md"
            tabIndex={isHidden ? -1 : undefined}
          >
            {t("Download Latest Release", "Descargar última versión")}
          </LoopsiiButton>
          <LoopsiiButton
            href={TESTFLIGHT_URL}
            external
            variant={isDark ? "onDark" : "secondary"}
            size="md"
            tabIndex={isHidden ? -1 : undefined}
          >
            {t("iPhone TestFlight", "iPhone TestFlight")}
          </LoopsiiButton>
        </div>

        <div
          className={
            isDark
              ? "flex flex-wrap items-center gap-x-4 gap-y-1.5 text-[13px] font-medium text-white/70"
              : "flex flex-wrap items-center gap-x-4 gap-y-1.5 text-[13px] font-medium text-[#6e6e73]"
          }
        >
          <a
            href={ALL_RELEASES_URL}
            target="_blank"
            rel="noopener noreferrer"
            tabIndex={isHidden ? -1 : undefined}
            className={
              isDark
                ? "underline decoration-white/25 underline-offset-4 transition-colors hover:text-white hover:decoration-white"
                : "underline decoration-[#d4d4d4] underline-offset-4 transition-colors hover:text-[#1c1c1e] hover:decoration-[#1c1c1e]"
            }
          >
            {t("All releases", "Todas las versiones")}
          </a>
          <span aria-hidden="true" className={isDark ? "text-white/25" : "text-[#d4d4d4]"}>
            ·
          </span>
          <a
            href={GITHUB_URL}
            target="_blank"
            rel="noopener noreferrer"
            tabIndex={isHidden ? -1 : undefined}
            className={
              isDark
                ? "underline decoration-white/25 underline-offset-4 transition-colors hover:text-white hover:decoration-white"
                : "underline decoration-[#d4d4d4] underline-offset-4 transition-colors hover:text-[#1c1c1e] hover:decoration-[#1c1c1e]"
            }
          >
            GitHub
          </a>
          <span aria-hidden="true" className={isDark ? "text-white/25" : "text-[#d4d4d4]"}>
            ·
          </span>
          <a
            href={DOCS_URL}
            target="_blank"
            rel="noopener noreferrer"
            tabIndex={isHidden ? -1 : undefined}
            className={
              isDark
                ? "underline decoration-white/25 underline-offset-4 transition-colors hover:text-white hover:decoration-white"
                : "underline decoration-[#d4d4d4] underline-offset-4 transition-colors hover:text-[#1c1c1e] hover:decoration-[#1c1c1e]"
            }
          >
            {t("Docs", "Docs")}
          </a>
        </div>
      </div>
    </div>
  )
}

export function DownloadSection() {
  const { t } = useLang()
  const reduced = usePrefersReducedMotion()
  const sectionRef = useRef<HTMLElement>(null)
  const dialRef = useRef<HTMLDivElement>(null)
  const canvasRef = useRef<HTMLCanvasElement>(null)
  const hourHandRef = useRef<HTMLDivElement>(null)
  const minHandRef = useRef<HTMLDivElement>(null)
  const secHandRef = useRef<HTMLDivElement>(null)
  const counterRef = useRef<HTMLSpanElement>(null)
  const countPlayedRef = useRef(false)
  const bodiesRef = useRef<AvatarBody[] | null>(null)
  const pointerRef = useRef<{ x: number; y: number; active: boolean }>({
    x: 0,
    y: 0,
    active: false,
  })
  const blastRef = useRef<((ox: number, oy: number) => void) | null>(null)
  const inView = useInView(sectionRef, "160px 0px")

  const [mode, setMode] = useState<PlatformMode>("macos")
  const [peelingMode, setPeelingMode] = useState<PlatformMode | null>(null)
  const [peelActive, setPeelActive] = useState(false)
  const [peekHover, setPeekHover] = useState(false)
  const [copied, setCopied] = useState(false)
  const peelTimerRef = useRef<number | null>(null)
  const peelRafRef = useRef<number | null>(null)
  const copyTimerRef = useRef<number | null>(null)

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

  useEffect(() => {
    return () => {
      clearPeelTimers()
      if (copyTimerRef.current !== null) {
        window.clearTimeout(copyTimerRef.current)
      }
    }
  }, [clearPeelTimers])

  const selectMode = useCallback(
    (next: PlatformMode) => {
      if (next === mode) return
      clearPeelTimers()
      const departing = mode
      setMode(next)
      if (reduced) {
        setPeelingMode(null)
        setPeelActive(false)
        return
      }
      setPeelingMode(departing)
      setPeelActive(false)
      peelRafRef.current = window.requestAnimationFrame(() => {
        peelRafRef.current = window.requestAnimationFrame(() => {
          setPeelActive(true)
        })
      })
      peelTimerRef.current = window.setTimeout(() => {
        setPeelingMode(null)
        setPeelActive(false)
        peelTimerRef.current = null
      }, 860)
    },
    [clearPeelTimers, mode, reduced],
  )

  const handleCopy = useCallback(() => {
    if (typeof navigator === "undefined" || !("clipboard" in navigator)) return
    void navigator.clipboard.writeText("mh status\nmh pair --qr").then(() => {
      setCopied(true)
      if (copyTimerRef.current !== null) window.clearTimeout(copyTimerRef.current)
      copyTimerRef.current = window.setTimeout(() => {
        setCopied(false)
        copyTimerRef.current = null
      }, 1800)
    })
  }, [])

  // Ease-out 1,525+ count-up via ref (zero React re-renders per frame)
  useEffect(() => {
    const el = counterRef.current
    if (!el) return
    if (reduced) {
      el.textContent = "1,525+"
      countPlayedRef.current = true
      return
    }
    if (!inView || countPlayedRef.current) return

    countPlayedRef.current = true
    const startTime = performance.now()
    let rafId = 0

    const tick = (now: number) => {
      const p = Math.min(1, (now - startTime) / COUNT_DURATION_MS)
      const eased = 1 - Math.pow(1 - p, 3)
      const current = Math.round(eased * TARGET_TESTS)
      el.textContent = `${current.toLocaleString("en-US")}${p >= 1 ? "+" : ""}`
      if (p < 1) {
        rafId = window.requestAnimationFrame(tick)
      }
    }

    rafId = window.requestAnimationFrame(tick)
    return () => {
      window.cancelAnimationFrame(rafId)
    }
  }, [inView, reduced])

  // Interactive Canvas2D Monochrome Mango Clock + 16 colorful colliding Fold avatars
  useEffect(() => {
    const canvas = canvasRef.current
    const dial = dialRef.current
    if (!canvas || !dial) return
    const ctx = canvas.getContext("2d")
    if (!ctx) return

    if (!bodiesRef.current) {
      bodiesRef.current = reduced ? getStaticBodies() : createBodies()
    }

    let size = Math.max(180, Math.round(dial.clientWidth))
    let dpr = Math.min(window.devicePixelRatio || 1, 2)

    const resize = () => {
      size = Math.max(180, Math.round(dial.clientWidth))
      dpr = Math.min(window.devicePixelRatio || 1, 2)
      canvas.width = Math.round(size * dpr)
      canvas.height = Math.round(size * dpr)
    }
    resize()

    const drawFrame = (timeSec: number, hourDeg: number, minDeg: number, secDeg: number) => {
      if (hourHandRef.current) {
        hourHandRef.current.style.transform = `translate3d(-50%, 0, 0) rotate(${hourDeg.toFixed(2)}deg)`
      }
      if (minHandRef.current) {
        minHandRef.current.style.transform = `translate3d(-50%, 0, 0) rotate(${minDeg.toFixed(2)}deg)`
      }
      if (secHandRef.current) {
        secHandRef.current.style.transform = `translate3d(-50%, 0, 0) rotate(${secDeg.toFixed(2)}deg)`
      }

      ctx.setTransform(dpr, 0, 0, dpr, 0, 0)
      ctx.clearRect(0, 0, size, size)

      const bodies = bodiesRef.current ?? []
      const cx = size / 2
      const cy = size / 2

      for (const body of bodies) {
        const px = cx + body.x * size
        const py = cy + body.y * size
        const drawSize = body.radius * 2 * size
        const pose = computeFoldPose(timeSec, body.seedOffset, {
          animated: !reduced,
          sleeping: false,
        })
        ctx.save()
        ctx.translate(px, py)
        ctx.rotate(body.angle)
        ctx.translate(-drawSize / 2, -drawSize / 2)
        drawFoldAvatar(ctx, drawSize, {
          shape: body.shape,
          eyes: body.eyes,
          color: body.color,
          pose,
          showFace: true,
        })
        ctx.restore()
      }
    }

    // Static crisp 10:10 frame under reduced motion
    if (reduced) {
      drawFrame(0, 305, 60, 150)
      const ro = new ResizeObserver(() => {
        resize()
        drawFrame(0, 305, 60, 150)
      })
      ro.observe(dial)
      return () => {
        ro.disconnect()
      }
    }

    // Pause completely at 0% CPU when offscreen
    if (!inView) return

    const ro = new ResizeObserver(resize)
    ro.observe(dial)

    blastRef.current = (ox: number, oy: number) => {
      const bodies = bodiesRef.current
      if (!bodies) return
      for (const b of bodies) {
        const dx = b.x - ox
        const dy = b.y - oy
        const dist = Math.max(0.08, Math.hypot(dx, dy))
        const force = Math.max(0.18, 0.55 - dist) * 1.4
        b.vx += (dx / dist) * force
        b.vy += (dy / dist) * force - 0.42
        b.va += (dx >= 0 ? 1 : -1) * 0.9
      }
    }

    let rafId = 0
    let lastMs = performance.now()
    let prevSecRad = 0
    let initializedHand = false

    const stepPhysics = (dtTotal: number, secRad: number) => {
      const bodies = bodiesRef.current
      if (!bodies) return
      const substeps = 2
      const dt = dtTotal / substeps
      const gravity = 0.78
      const restitution = 0.48
      const handAngVel = initializedHand ? (secRad - prevSecRad) / Math.max(dtTotal, 0.008) : 0
      prevSecRad = secRad
      initializedHand = true

      const hx = Math.sin(secRad)
      const hy = -Math.cos(secRad)
      const ptr = pointerRef.current

      for (let step = 0; step < substeps; step += 1) {
        for (const b of bodies) {
          b.vy += gravity * dt
          if (ptr.active) {
            const dx = b.x - ptr.x
            const dy = b.y - ptr.y
            const distSq = dx * dx + dy * dy
            if (distSq < 0.032 && distSq > 1e-6) {
              const dist = Math.sqrt(distSq)
              const push = ((0.18 - dist) / 0.18) * 1.4 * dt
              b.vx += (dx / dist) * push
              b.vy += (dy / dist) * push
              b.va += (dx - dy) * 0.6 * dt
            }
          }

          const proj = b.x * hx + b.y * hy
          if (proj > 0.04 && proj < 0.42) {
            const perpX = b.x - hx * proj
            const perpY = b.y - hy * proj
            const perpDist = Math.hypot(perpX, perpY)
            if (perpDist < b.radius + 0.014) {
              const nx = -hy
              const ny = hx
              const speedPush = Math.max(0.18, Math.min(0.65, Math.abs(handAngVel) * 0.25)) * dt
              b.vx += nx * speedPush * 2.1
              b.vy += ny * speedPush * 2.1
              b.va += speedPush * 1.8
            }
          }

          b.vx *= 0.992
          b.vy *= 0.992
          b.va *= 0.96
          b.x += b.vx * dt
          b.y += b.vy * dt
          b.angle += b.va * dt
          b.angle = Math.max(-0.55, Math.min(0.55, b.angle))

          const dist = Math.hypot(b.x, b.y)
          const maxDist = DIAL_RIM - b.radius
          if (dist > maxDist && dist > 1e-6) {
            const nx = b.x / dist
            const ny = b.y / dist
            b.x = nx * maxDist
            b.y = ny * maxDist
            const vn = b.vx * nx + b.vy * ny
            if (vn > 0) {
              b.vx -= (1 + restitution) * vn * nx
              b.vy -= (1 + restitution) * vn * ny
              const tangent = -b.vx * ny + b.vy * nx
              b.va += tangent * 0.35
            }
          }
        }

        for (let i = 0; i < bodies.length; i += 1) {
          const a = bodies[i]
          if (!a) continue
          for (let j = i + 1; j < bodies.length; j += 1) {
            const b = bodies[j]
            if (!b) continue
            const dx = b.x - a.x
            const dy = b.y - a.y
            const minDist = a.radius + b.radius
            const distSq = dx * dx + dy * dy
            if (distSq < minDist * minDist && distSq > 1e-8) {
              const dist = Math.sqrt(distSq)
              const nx = dx / dist
              const ny = dy / dist
              const overlap = (minDist - dist) * 0.5
              a.x -= nx * overlap
              a.y -= ny * overlap
              b.x += nx * overlap
              b.y += ny * overlap

              const rvx = b.vx - a.vx
              const rvy = b.vy - a.vy
              const vn = rvx * nx + rvy * ny
              if (vn < 0) {
                const impulse = -(1 + restitution) * vn * 0.5
                a.vx -= impulse * nx
                a.vy -= impulse * ny
                b.vx += impulse * nx
                b.vy += impulse * ny
                const spin = (rvx * -ny + rvy * nx) * 0.14
                a.va -= spin
                b.va += spin
              }
            }
          }
        }
      }
    }

    const loop = (nowMs: number) => {
      if (document.hidden) {
        lastMs = nowMs
        rafId = window.requestAnimationFrame(loop)
        return
      }
      const dt = Math.min(0.033, Math.max(0.001, (nowMs - lastMs) / 1000))
      lastMs = nowMs

      const d = new Date()
      const seconds = d.getSeconds() + d.getMilliseconds() / 1000
      const minutes = d.getMinutes() + seconds / 60
      const hours = (d.getHours() % 12) + minutes / 60
      const secDeg = seconds * 6
      const minDeg = minutes * 6
      const hourDeg = hours * 30
      const secRad = (secDeg * Math.PI) / 180

      stepPhysics(dt, secRad)
      drawFrame(nowMs / 1000, hourDeg, minDeg, secDeg)

      rafId = window.requestAnimationFrame(loop)
    }

    rafId = window.requestAnimationFrame(loop)

    return () => {
      blastRef.current = null
      window.cancelAnimationFrame(rafId)
      ro.disconnect()
    }
  }, [inView, reduced])

  const handlePointerMove = useCallback((e: React.PointerEvent<HTMLDivElement>) => {
    const dial = dialRef.current
    if (!dial) return
    const rect = dial.getBoundingClientRect()
    pointerRef.current = {
      x: (e.clientX - rect.left) / rect.width - 0.5,
      y: (e.clientY - rect.top) / rect.height - 0.5,
      active: true,
    }
  }, [])

  const handlePointerLeave = useCallback(() => {
    pointerRef.current.active = false
  }, [])

  const handleDialClick = useCallback(
    (e: React.MouseEvent<HTMLDivElement>) => {
      if (reduced) return
      const dial = dialRef.current
      if (!dial) return
      const rect = dial.getBoundingClientRect()
      const ox = (e.clientX - rect.left) / rect.width - 0.5
      const oy = (e.clientY - rect.top) / rect.height - 0.5
      blastRef.current?.(ox, oy)
    },
    [reduced],
  )

  const isLinux = mode === "linux"
  const activeSpec = PLATFORMS[mode]
  const showPeek = peekHover && !reduced && peelingMode === null

  return (
    <section
      ref={sectionRef}
      id="download"
      className="loopsii-grid-band relative z-[3] overflow-x-clip py-[calc(var(--u)*96)] max-[479px]:py-[calc(var(--u)*72)]"
    >
      <div className="loopsii-container mx-auto max-w-[2560px]">
        {/* Centered header + overshoot monochrome pill toggle */}
        <div className="flex flex-col items-center text-center">
          <h2 className="loopsii-h2 max-w-[820px] text-balance text-[#1c1c1e]">
            {t(
              "Self-hosted. Free. Ready in minutes.",
              "Autoalojado. Gratis. Listo en minutos.",
            )}
          </h2>

          <div
            className="mt-[calc(var(--u)*36)] flex flex-wrap items-center justify-center gap-4 max-[479px]:mt-[calc(var(--u)*24)] max-[479px]:gap-2.5"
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
              className={`cursor-pointer font-display text-[clamp(17px,calc(26*var(--u)),28px)] font-medium leading-[1.2] tracking-[-0.025em] text-[#1c1c1e] transition-opacity duration-300 ${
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
              className="relative h-[38px] w-[78px] shrink-0 cursor-pointer rounded-full border border-[#1c1c1e] bg-white max-[479px]:h-[30px] max-[479px]:w-[62px]"
            >
              <span
                aria-hidden="true"
                data-active={isLinux}
                className="pointer-events-none absolute top-[3px] left-[3px] size-[30px] translate-x-0 rounded-full bg-[#1c1c1e] data-[active=true]:translate-x-[40px] max-[479px]:size-[22px] max-[479px]:data-[active=true]:translate-x-[32px]"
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
              className={`cursor-pointer font-display text-[clamp(17px,calc(26*var(--u)),28px)] font-medium leading-[1.2] tracking-[-0.025em] text-[#1c1c1e] transition-opacity duration-300 ${
                isLinux ? "opacity-100" : "opacity-45 hover:opacity-75"
              }`}
            >
              Linux + iPhone
            </button>
          </div>
        </div>

        {/* Asymmetric 2-column layout */}
        <div className="mx-auto mt-[calc(var(--u)*44)] grid w-full max-w-[1260px] grid-cols-1 gap-5 lg:grid-cols-[1.05fr_0.95fr] lg:items-stretch">
          {/* Left card: tactile 3D flip/peel platform download card */}
          <div className="relative min-h-[540px] w-full [perspective:1400px]">
            <div
              className="relative h-full w-full will-change-transform"
              style={{
                transform:
                  peelingMode !== null && !peelActive && !reduced
                    ? "scale(0.985)"
                    : "scale(1)",
                transition: reduced ? "none" : "transform 0.6s cubic-bezier(0.22, 1, 0.36, 1)",
              }}
            >
              <PlatformCardFace spec={activeSpec} copied={copied} onCopy={handleCopy} />

              <div
                aria-hidden="true"
                className="pointer-events-none absolute inset-0 rounded-[24px]"
                style={{
                  background:
                    "linear-gradient(135deg, rgba(28,28,30,0.2) 0%, rgba(28,28,30,0.05) 38%, transparent 65%)",
                  opacity:
                    peelingMode !== null && !peelActive
                      ? 0.85
                      : showPeek
                        ? 0.18
                        : 0,
                  transition: reduced ? "none" : "opacity 0.5s ease-out",
                }}
              />
            </div>

            {peelingMode !== null ? (
              <div
                aria-hidden="true"
                className="pointer-events-none absolute inset-0 z-10 overflow-hidden rounded-[24px] shadow-[0_26px_60px_-20px_rgba(28,28,30,0.35)] will-change-transform"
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
                <PlatformCardFace
                  spec={PLATFORMS[peelingMode]}
                  copied={copied}
                  onCopy={handleCopy}
                  isHidden
                />
                <div
                  className="pointer-events-none absolute inset-0"
                  style={{
                    background:
                      "linear-gradient(130deg, rgba(255,255,255,0.32) 0%, rgba(255,255,255,0.04) 28%, rgba(28,28,30,0.16) 72%, rgba(28,28,30,0.28) 100%)",
                    opacity: peelActive ? 0.9 : 0,
                    transition: "opacity 0.5s ease-out",
                  }}
                />
              </div>
            ) : showPeek ? (
              <div
                aria-hidden="true"
                className="pointer-events-none absolute inset-0 z-10 overflow-hidden rounded-[24px] shadow-[0_14px_30px_-14px_rgba(28,28,30,0.24)]"
                style={{
                  transformOrigin: "bottom right",
                  transform: "translate3d(1.2%, -0.8%, 12px) rotate3d(-0.35, 0.72, -0.1, 5deg)",
                  transition: "transform 0.45s cubic-bezier(0.22, 1, 0.36, 1)",
                }}
              >
                <PlatformCardFace
                  spec={activeSpec}
                  copied={copied}
                  onCopy={handleCopy}
                  isHidden
                />
              </div>
            ) : null}
          </div>

          {/* Right card: crisp monochrome counter + interactive living Mango Clock */}
          <div className="flex flex-col justify-between gap-7 rounded-[24px] border border-[#e5e5e5] bg-white p-7 sm:p-8">
            <div className="flex flex-col gap-3 sm:flex-row sm:items-start sm:justify-between sm:gap-5">
              <div className="shrink-0">
                <span
                  ref={counterRef}
                  className="block font-display text-[clamp(48px,5vw,76px)] font-semibold leading-[0.88] tracking-[-0.04em] text-[#1c1c1e] tabular-nums"
                >
                  {reduced ? "1,525+" : "0"}
                </span>
              </div>
              <div className="flex max-w-[260px] flex-col gap-1 sm:pt-1">
                <p className="text-[16px] font-medium leading-[1.22] tracking-[-0.015em] text-[#1c1c1e] sm:text-[17px]">
                  {t(
                    "Automated tests across Rust, Desktop & iOS",
                    "Pruebas automáticas en Rust, Escritorio e iOS",
                  )}
                </p>
                <p className="font-mono text-[11px] uppercase tracking-[0.06em] text-[#6e6e73]">
                  {t("v0.1.3 · Zero cloud lock-in", "v0.1.3 · Cero dependencia en la nube")}
                </p>
              </div>
            </div>

            {/* Interactive Monochrome Mango Clock */}
            <div
              ref={dialRef}
              onPointerMove={handlePointerMove}
              onPointerLeave={handlePointerLeave}
              onClick={handleDialClick}
              role="img"
              aria-label={t(
                "Interactive clock filled with 16 animated Mango Harness Fold avatars that bounce and react when clicked",
                "Reloj interactivo con 16 avatares Fold animados de Mango Harness que rebotan y reaccionan al hacer clic",
              )}
              className="relative mx-auto aspect-square w-full max-w-[400px] cursor-pointer overflow-hidden rounded-full border border-[#1c1c1e]/15 bg-white select-none touch-none"
            >
              {/* Layer 1: 60 monochrome SVG tick marks */}
              <svg
                aria-hidden="true"
                viewBox="0 0 100 100"
                className="pointer-events-none absolute inset-0 h-full w-full"
              >
                {CLOCK_TICKS.map((tick) => (
                  <line
                    key={tick.i}
                    x1={tick.x1}
                    y1={tick.y1}
                    x2={tick.x2}
                    y2={tick.y2}
                    stroke={tick.isHour ? "#1c1c1e" : "#8e8e93"}
                    strokeWidth={tick.isHour ? 0.72 : 0.36}
                    strokeLinecap="round"
                  />
                ))}
              </svg>

              {/* Layer 2: Canvas2D physics simulation of 16 colorful Fold avatars */}
              <canvas
                ref={canvasRef}
                aria-hidden="true"
                className="pointer-events-none absolute inset-0 h-full w-full"
              />

              {/* Layer 3: Strict monochrome clock hands & center pivot */}
              <div
                ref={hourHandRef}
                aria-hidden="true"
                className="pointer-events-none absolute bottom-1/2 left-1/2 h-[24%] w-[5.5px] origin-bottom rounded-full bg-[#1c1c1e] will-change-transform"
                style={{ transform: "translate3d(-50%, 0, 0) rotate(305deg)" }}
              />
              <div
                ref={minHandRef}
                aria-hidden="true"
                className="pointer-events-none absolute bottom-1/2 left-1/2 h-[33%] w-[4.5px] origin-bottom rounded-full bg-[#3a3a3c] will-change-transform"
                style={{ transform: "translate3d(-50%, 0, 0) rotate(60deg)" }}
              />
              <div
                ref={secHandRef}
                aria-hidden="true"
                className="pointer-events-none absolute bottom-1/2 left-1/2 h-[41%] w-[2px] origin-bottom rounded-full bg-[#6e6e73] will-change-transform"
                style={{ transform: "translate3d(-50%, 0, 0) rotate(150deg)" }}
              />
              <span
                aria-hidden="true"
                className="pointer-events-none absolute top-1/2 left-1/2 size-[10px] -translate-x-1/2 -translate-y-1/2 rounded-full bg-[#1c1c1e] ring-2 ring-white"
              />
            </div>

            <p className="m-0 text-center font-mono text-[11px] uppercase tracking-[0.06em] text-[#8e8e93]">
              {reduced
                ? t(
                    "16 living Fold avatars · static 10:10 view",
                    "16 avatares Fold · vista estática 10:10",
                  )
                : t(
                    "Tap or hover the dial to bounce all 16 avatars",
                    "Toca o mueve el cursor para hacer rebotar los 16 avatares",
                  )}
            </p>
          </div>
        </div>
      </div>
    </section>
  )
}
