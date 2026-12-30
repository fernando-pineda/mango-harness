import { useCallback, useEffect, useMemo, useRef, useState } from "react"
import { MangoFoldAvatar, type FoldEyesId, type FoldShapeId } from "@/components/avatars"
import { LoopsiiButton } from "@/components/ui/LoopsiiButton"
import { GITHUB_URL, RELEASES_URL, TESTFLIGHT_URL } from "@/data/links"
import { useLang } from "@/i18n/lang"
import { ensureGsap, gsap, useInView, usePrefersReducedMotion } from "@/lib/motion"

type GridMode = "desktop" | "tablet" | "mobile"

interface HeroCellSpec {
  readonly id: string
  readonly col: number
  readonly row: number
  readonly shape: FoldShapeId
  readonly color: string
  readonly eyes: FoldEyesId
  readonly hoverEyes: FoldEyesId
  readonly seed: number
  readonly fixed?: boolean
}

const SHIFT_EYES: readonly FoldEyesId[] = [
  "happy",
  "curious",
  "excited",
  "wink",
  "focused",
  "thinking",
]

const HERO_PHRASES_EN = [
  "persistent bots",
  "bot groups",
  "scheduled tasks",
  "bot watchers",
  "UI journeys",
  "memories & wiki",
  "providers",
  "iPhone",
] as const

const HERO_PHRASES_ES = [
  "tus bots persistentes",
  "tus grupos de bots",
  "tus tareas programadas",
  "tus watchers",
  "tus journeys UI",
  "tus memorias y wiki",
  "tus proveedores",
  "tu iPhone",
] as const

// 3×11 desktop grid (25 animated Fold avatars + 8 empty breathing slots).
// Every avatar floats directly on the clean #ffffff hairline grid — zero cards or tiles.
const DESKTOP_CELLS: readonly HeroCellSpec[] = [
  // Row 0 (8 occupied, empty: 3, 6, 9)
  { id: "d-0-0", col: 0, row: 0, shape: "pocket", color: "#8fb3f5", eyes: "curious", hoverEyes: "excited", seed: 11 },
  { id: "d-1-0", col: 1, row: 0, shape: "petal", color: "#a2e2bc", eyes: "calm", hoverEyes: "happy", seed: 12 },
  { id: "d-2-0", col: 2, row: 0, shape: "diamond", color: "#f97316", eyes: "focused", hoverEyes: "wink", seed: 13 },
  { id: "d-4-0", col: 4, row: 0, shape: "flower", color: "#18181b", eyes: "happy", hoverEyes: "excited", seed: 14 },
  { id: "d-5-0", col: 5, row: 0, shape: "cloud", color: "#b494f0", eyes: "thinking", hoverEyes: "curious", seed: 15 },
  { id: "d-7-0", col: 7, row: 0, shape: "escudo", color: "#f29191", eyes: "focused", hoverEyes: "shook", seed: 17 },
  { id: "d-8-0", col: 8, row: 0, shape: "heart", color: "#f094d0", eyes: "happy", hoverEyes: "excited", seed: 18 },
  { id: "d-10-0", col: 10, row: 0, shape: "star", color: "#d4ed95", eyes: "wink", hoverEyes: "happy", seed: 16 },

  // Row 1 (8 occupied incl. fixed pinned bot at col 5; empty: 0, 8, 10)
  { id: "d-1-1", col: 1, row: 1, shape: "star", color: "#d4ed95", eyes: "excited", hoverEyes: "wink", seed: 21 },
  { id: "d-2-1", col: 2, row: 1, shape: "pocket", color: "#f8c48d", eyes: "neutral", hoverEyes: "happy", seed: 22 },
  { id: "d-3-1", col: 3, row: 1, shape: "diamond", color: "#18181b", eyes: "curious", hoverEyes: "excited", seed: 23 },
  { id: "d-4-1", col: 4, row: 1, shape: "petal", color: "#91dcf2", eyes: "happy", hoverEyes: "wink", seed: 24 },
  { id: "d-anchor", col: 5, row: 1, shape: "slender", color: "#f8c48d", eyes: "happy", hoverEyes: "excited", seed: 1, fixed: true },
  { id: "d-6-1", col: 6, row: 1, shape: "cloud", color: "#8fb3f5", eyes: "calm", hoverEyes: "curious", seed: 26 },
  { id: "d-7-1", col: 7, row: 1, shape: "flower", color: "#a3e0df", eyes: "thinking", hoverEyes: "happy", seed: 27 },
  { id: "d-9-1", col: 9, row: 1, shape: "heart", color: "#f97316", eyes: "excited", hoverEyes: "happy", seed: 28 },

  // Row 2 (9 occupied, empty: 2, 7)
  { id: "d-0-2", col: 0, row: 2, shape: "escudo", color: "#a2e2bc", eyes: "focused", hoverEyes: "happy", seed: 31 },
  { id: "d-1-2", col: 1, row: 2, shape: "cloud", color: "#18181b", eyes: "curious", hoverEyes: "excited", seed: 32 },
  { id: "d-3-2", col: 3, row: 2, shape: "flower", color: "#b494f0", eyes: "happy", hoverEyes: "wink", seed: 33 },
  { id: "d-4-2", col: 4, row: 2, shape: "petal", color: "#f29191", eyes: "wink", hoverEyes: "excited", seed: 34 },
  { id: "d-5-2", col: 5, row: 2, shape: "pocket", color: "#a3e0df", eyes: "calm", hoverEyes: "happy", seed: 35 },
  { id: "d-6-2", col: 6, row: 2, shape: "star", color: "#f094d0", eyes: "excited", hoverEyes: "curious", seed: 36 },
  { id: "d-8-2", col: 8, row: 2, shape: "diamond", color: "#91dcf2", eyes: "thinking", hoverEyes: "focused", seed: 37 },
  { id: "d-9-2", col: 9, row: 2, shape: "escudo", color: "#18181b", eyes: "neutral", hoverEyes: "excited", seed: 38 },
  { id: "d-10-2", col: 10, row: 2, shape: "heart", color: "#d4ed95", eyes: "happy", hoverEyes: "wink", seed: 39 },
]

// 3×7 tablet grid (15 animated Fold avatars + 6 empty breathing slots).
const TABLET_CELLS: readonly HeroCellSpec[] = [
  // Row 0 (5 occupied, empty: 1, 5)
  { id: "t-0-0", col: 0, row: 0, shape: "pocket", color: "#8fb3f5", eyes: "curious", hoverEyes: "excited", seed: 41 },
  { id: "t-2-0", col: 2, row: 0, shape: "flower", color: "#18181b", eyes: "happy", hoverEyes: "excited", seed: 42 },
  { id: "t-3-0", col: 3, row: 0, shape: "cloud", color: "#b494f0", eyes: "thinking", hoverEyes: "curious", seed: 43 },
  { id: "t-4-0", col: 4, row: 0, shape: "star", color: "#d4ed95", eyes: "wink", hoverEyes: "happy", seed: 44 },
  { id: "t-6-0", col: 6, row: 0, shape: "heart", color: "#f094d0", eyes: "happy", hoverEyes: "excited", seed: 45 },
  // Row 1 (5 occupied incl. fixed anchor at 3, empty: 0, 6)
  { id: "t-1-1", col: 1, row: 1, shape: "diamond", color: "#f29191", eyes: "curious", hoverEyes: "excited", seed: 46 },
  { id: "t-2-1", col: 2, row: 1, shape: "petal", color: "#91dcf2", eyes: "happy", hoverEyes: "wink", seed: 47 },
  { id: "t-anchor", col: 3, row: 1, shape: "slender", color: "#f8c48d", eyes: "happy", hoverEyes: "excited", seed: 1, fixed: true },
  { id: "t-4-1", col: 4, row: 1, shape: "escudo", color: "#a2e2bc", eyes: "focused", hoverEyes: "happy", seed: 49 },
  { id: "t-5-1", col: 5, row: 1, shape: "heart", color: "#f97316", eyes: "excited", hoverEyes: "happy", seed: 50 },
  // Row 2 (5 occupied, empty: 2, 4)
  { id: "t-0-2", col: 0, row: 2, shape: "cloud", color: "#18181b", eyes: "curious", hoverEyes: "excited", seed: 51 },
  { id: "t-1-2", col: 1, row: 2, shape: "flower", color: "#b494f0", eyes: "happy", hoverEyes: "wink", seed: 52 },
  { id: "t-3-2", col: 3, row: 2, shape: "pocket", color: "#a3e0df", eyes: "calm", hoverEyes: "happy", seed: 53 },
  { id: "t-5-2", col: 5, row: 2, shape: "diamond", color: "#91dcf2", eyes: "thinking", hoverEyes: "focused", seed: 54 },
  { id: "t-6-2", col: 6, row: 2, shape: "escudo", color: "#18181b", eyes: "neutral", hoverEyes: "excited", seed: 55 },
]

// 3×5 mobile grid (10 animated Fold avatars + 5 empty breathing slots).
const MOBILE_CELLS: readonly HeroCellSpec[] = [
  // Row 0 (3 occupied, empty: 1, 3)
  { id: "m-0-0", col: 0, row: 0, shape: "pocket", color: "#8fb3f5", eyes: "curious", hoverEyes: "excited", seed: 61 },
  { id: "m-2-0", col: 2, row: 0, shape: "flower", color: "#18181b", eyes: "happy", hoverEyes: "excited", seed: 62 },
  { id: "m-4-0", col: 4, row: 0, shape: "heart", color: "#f094d0", eyes: "wink", hoverEyes: "excited", seed: 63 },
  // Row 1 (3 occupied incl. fixed anchor at 2, empty: 0, 4)
  { id: "m-1-1", col: 1, row: 1, shape: "petal", color: "#91dcf2", eyes: "happy", hoverEyes: "wink", seed: 64 },
  { id: "m-anchor", col: 2, row: 1, shape: "slender", color: "#f8c48d", eyes: "happy", hoverEyes: "excited", seed: 1, fixed: true },
  { id: "m-3-1", col: 3, row: 1, shape: "diamond", color: "#f29191", eyes: "focused", hoverEyes: "excited", seed: 66 },
  // Row 2 (4 occupied, empty: 2)
  { id: "m-0-2", col: 0, row: 2, shape: "cloud", color: "#b494f0", eyes: "thinking", hoverEyes: "curious", seed: 67 },
  { id: "m-1-2", col: 1, row: 2, shape: "star", color: "#d4ed95", eyes: "excited", hoverEyes: "happy", seed: 68 },
  { id: "m-3-2", col: 3, row: 2, shape: "escudo", color: "#a2e2bc", eyes: "calm", hoverEyes: "happy", seed: 69 },
  { id: "m-4-2", col: 4, row: 2, shape: "pocket", color: "#f97316", eyes: "curious", hoverEyes: "excited", seed: 70 },
]

const GRID_CONFIG: Record<GridMode, { readonly cols: number; readonly cells: readonly HeroCellSpec[] }> = {
  desktop: { cols: 11, cells: DESKTOP_CELLS },
  tablet: { cols: 7, cells: TABLET_CELLS },
  mobile: { cols: 5, cells: MOBILE_CELLS },
}

const DIRS: readonly (readonly [number, number])[] = [
  [1, 0],
  [-1, 0],
  [0, 1],
  [0, -1],
]

function detectGridMode(): GridMode {
  if (typeof window === "undefined") return "desktop"
  if (window.matchMedia("(min-width: 1024px)").matches) return "desktop"
  if (window.matchMedia("(min-width: 640px)").matches) return "tablet"
  return "mobile"
}

function cellKey(col: number, row: number): string {
  return `${String(col)}:${String(row)}`
}

function shuffleInPlace<T>(arr: T[]): T[] {
  for (let i = arr.length - 1; i > 0; i -= 1) {
    const j = Math.floor(Math.random() * (i + 1))
    const a = arr[i]
    const b = arr[j]
    if (a !== undefined && b !== undefined) {
      arr[i] = b
      arr[j] = a
    }
  }
  return arr
}

interface HeroAvatarGridProps {
  readonly mode: GridMode
  readonly active: boolean
  readonly reducedMotion: boolean
  readonly onStep: (stepCount: number) => void
}

function HeroAvatarGrid({ mode, active, reducedMotion, onStep }: HeroAvatarGridProps) {
  const { t } = useLang()
  const { cols, cells } = GRID_CONFIG[mode]
  const rows = 3

  const gridRef = useRef<HTMLDivElement | null>(null)
  const cellRefs = useRef<(HTMLDivElement | null)[]>([])
  const spotRefs = useRef<(HTMLDivElement | null)[]>([])
  const onStepRef = useRef(onStep)
  const [eyesOverrides, setEyesOverrides] = useState<Readonly<Record<string, FoldEyesId>>>({})

  useEffect(() => {
    onStepRef.current = onStep
  }, [onStep])

  // Position cells initially and run autonomous sliding + expression shifting
  useEffect(() => {
    ensureGsap()
    const total = cells.length
    const pos = cells.map((cell) => ({ col: cell.col, row: cell.row }))
    const lastDir = new Map<number, readonly [number, number]>()
    const occupied = new Map<string, number>()

    const cellEls = cellRefs.current.slice(0, total)
    const spotEls = spotRefs.current.slice(0, total)

    cells.forEach((cell, idx) => {
      occupied.set(cellKey(cell.col, cell.row), idx)
      const el = cellEls[idx]
      if (el) {
        gsap.set(el, { xPercent: cell.col * 100, yPercent: cell.row * 100 })
      }
      const spot = spotEls[idx]
      if (spot) {
        gsap.set(spot, { scale: 1 })
      }
    })

    if (!active || reducedMotion) return

    let stepCount = 0
    const targetMoves = mode === "mobile" ? 3 : 4

    const runStep = () => {
      const empties: [number, number][] = []
      for (let r = 0; r < rows; r += 1) {
        for (let c = 0; c < cols; c += 1) {
          if (!occupied.has(cellKey(c, r))) {
            empties.push([c, r])
          }
        }
      }
      shuffleInPlace(empties)

      const claimedCells = new Set<number>()
      const moves: {
        idx: number
        fromCol: number
        fromRow: number
        toCol: number
        toRow: number
        dx: number
        dy: number
      }[] = []

      for (const [emptyCol, emptyRow] of empties) {
        if (moves.length >= targetMoves) break
        const candidates: {
          idx: number
          fromCol: number
          fromRow: number
          dx: number
          dy: number
          back: boolean
        }[] = []

        for (const [dCol, dRow] of DIRS) {
          const nCol = emptyCol + dCol
          const nRow = emptyRow + dRow
          if (nCol < 0 || nCol >= cols || nRow < 0 || nRow >= rows) continue
          const idx = occupied.get(cellKey(nCol, nRow))
          if (idx === undefined || claimedCells.has(idx)) continue
          const spec = cells[idx]
          if (!spec || spec.fixed) continue
          const moveDx = emptyCol - nCol
          const moveDy = emptyRow - nRow
          const prev = lastDir.get(idx)
          const isBack = prev !== undefined && prev[0] === -moveDx && prev[1] === -moveDy
          candidates.push({ idx, fromCol: nCol, fromRow: nRow, dx: moveDx, dy: moveDy, back: isBack })
        }

        if (candidates.length === 0) continue
        const fresh = candidates.filter((c) => !c.back)
        const pool = fresh.length > 0 ? fresh : candidates
        const pick = pool[Math.floor(Math.random() * pool.length)]
        if (!pick) continue

        claimedCells.add(pick.idx)
        moves.push({
          idx: pick.idx,
          fromCol: pick.fromCol,
          fromRow: pick.fromRow,
          toCol: emptyCol,
          toRow: emptyRow,
          dx: pick.dx,
          dy: pick.dy,
        })
      }

      if (moves.length > 0) {
        for (const m of moves) {
          occupied.delete(cellKey(m.fromCol, m.fromRow))
        }
        for (const m of moves) {
          occupied.set(cellKey(m.toCol, m.toRow), m.idx)
          const entry = pos[m.idx]
          if (entry) {
            entry.col = m.toCol
            entry.row = m.toRow
          }
          lastDir.set(m.idx, [m.dx, m.dy])
          const el = cellEls[m.idx]
          if (el) {
            gsap.to(el, {
              xPercent: m.toCol * 100,
              yPercent: m.toRow * 100,
              duration: 0.55,
              ease: "power3.inOut",
              overwrite: "auto",
              force3D: true,
            })
          }
        }
      }

      // Shift eye expressions on 2 random movable avatars each beat
      const poolIndices: number[] = []
      for (let i = 0; i < total; i += 1) {
        if (!cells[i]?.fixed) poolIndices.push(i)
      }
      shuffleInPlace(poolIndices)
      const shiftTargets = poolIndices.slice(0, 2)
      if (shiftTargets.length > 0) {
        setEyesOverrides((prev) => {
          const next: Record<string, FoldEyesId> = { ...prev }
          for (const idx of shiftTargets) {
            const spec = cells[idx]
            if (!spec) continue
            const current = next[spec.id] ?? spec.eyes
            const choices = SHIFT_EYES.filter((e) => e !== current)
            const picked = choices[Math.floor(Math.random() * choices.length)]
            if (picked) next[spec.id] = picked
          }
          return next
        })
      }

      stepCount += 1
      onStepRef.current(stepCount)
    }

    const timer = window.setInterval(runStep, 1200)
    return () => {
      window.clearInterval(timer)
      for (const el of cellEls) {
        if (el) gsap.killTweensOf(el)
      }
    }
  }, [active, cells, cols, mode, reducedMotion])

  // Pointer proximity spotlight (fine desktop pointer only, paused offscreen)
  useEffect(() => {
    const grid = gridRef.current
    if (!grid || !active || reducedMotion) return
    if (!window.matchMedia("(hover: hover) and (pointer: fine)").matches) return

    ensureGsap()
    const spotEls = spotRefs.current.slice(0, cells.length)
    const setters = cells.map((_, idx) => {
      const el = spotEls[idx]
      if (!el) return null
      return gsap.quickTo(el, "scale", { duration: 0.36, ease: "power3.out" })
    })

    const radius = 128
    const minScale = 0.84
    let pointerX = -9999
    let pointerY = -9999
    let inside = false
    let rafId: number | null = null

    const updateSpotlight = () => {
      rafId = null
      if (!inside) {
        for (const set of setters) {
          if (set) set(1)
        }
        return
      }
      for (let i = 0; i < cells.length; i += 1) {
        const el = spotEls[i]
        const set = setters[i]
        if (!el || !set) continue
        const rect = el.getBoundingClientRect()
        const cx = rect.left + rect.width * 0.5
        const cy = rect.top + rect.height * 0.5
        const dist = Math.hypot(cx - pointerX, cy - pointerY)
        if (dist >= radius) {
          set(1)
        } else {
          const tDist = dist / radius
          const scale = dist < rect.width * 0.45 ? 1.05 : minScale + (1 - minScale) * tDist
          set(scale)
        }
      }
    }

    const schedule = () => {
      if (rafId === null) {
        rafId = window.requestAnimationFrame(updateSpotlight)
      }
    }

    const onMove = (e: PointerEvent) => {
      inside = true
      pointerX = e.clientX
      pointerY = e.clientY
      schedule()
    }

    const onLeave = () => {
      inside = false
      schedule()
    }

    grid.addEventListener("pointermove", onMove, { passive: true })
    grid.addEventListener("pointerleave", onLeave)

    return () => {
      grid.removeEventListener("pointermove", onMove)
      grid.removeEventListener("pointerleave", onLeave)
      if (rafId !== null) window.cancelAnimationFrame(rafId)
      for (const el of spotEls) {
        if (el) gsap.killTweensOf(el)
      }
    }
  }, [active, cells, reducedMotion])

  const cellWidthPct = `${String(100 / cols)}%`
  const cellHeightPct = `${String(100 / rows)}%`

  return (
    <div
      ref={gridRef}
      className="relative w-full overflow-hidden bg-[#ffffff]"
      style={{
        aspectRatio: `${String(cols)} / 3`,
        backgroundImage:
          "linear-gradient(90deg, #e5e5e5 1px, transparent 1px), linear-gradient(#e5e5e5 1px, transparent 1px)",
        backgroundSize: `${cellWidthPct} ${cellHeightPct}`,
        backgroundPosition: "-0.5px -0.5px",
      }}
      aria-label={t("Animated Mango Harness bots grid", "Cuadrícula animada de bots de Mango Harness")}
    >
      {cells.map((cell, idx) => {
        const currentEyes = eyesOverrides[cell.id] ?? cell.eyes
        return (
          <div
            key={cell.id}
            ref={(el) => {
              cellRefs.current[idx] = el
            }}
            className="absolute top-0 left-0 will-change-transform"
            style={{
              width: cellWidthPct,
              height: cellHeightPct,
              zIndex: cell.fixed ? 2 : 1,
            }}
          >
            <div
              ref={(el) => {
                spotRefs.current[idx] = el
              }}
              className="flex h-full w-full items-center justify-center p-[11%] will-change-transform"
            >
              <MangoFoldAvatar
                shape={cell.shape}
                eyes={currentEyes}
                hoverEyes={cell.hoverEyes}
                color={cell.color}
                responsive
                animated={active && !reducedMotion}
                trackPointer={active && !reducedMotion}
                interactive
                seed={cell.seed}
              />
            </div>
          </div>
        )
      })}
    </div>
  )
}

interface KineticHeadlineProps {
  readonly phrases: readonly string[]
  readonly activeIndex: number
  readonly prevIndex: number | null
  readonly reducedMotion: boolean
}

function splitWords(phrase: string): readonly string[] {
  return phrase.split(" ")
}

function KineticHeadline({ phrases, activeIndex, prevIndex, reducedMotion }: KineticHeadlineProps) {
  const phraseRefs = useRef<(HTMLSpanElement | null)[]>([])
  const activeTlRef = useRef<gsap.core.Timeline | null>(null)

  useEffect(() => {
    activeTlRef.current?.kill()
    activeTlRef.current = null

    if (reducedMotion || prevIndex === null || prevIndex === activeIndex) {
      phraseRefs.current.forEach((phraseEl, i) => {
        if (!phraseEl) return
        const chars = phraseEl.querySelectorAll<HTMLSpanElement>("[data-char]")
        gsap.killTweensOf(chars)
        gsap.set(chars, {
          opacity: i === activeIndex ? 1 : 0,
          scale: 1,
          yPercent: 0,
          rotation: 0,
          color: "#1c1c1e",
          fontWeight: 600,
        })
      })
      return
    }

    ensureGsap()

    phraseRefs.current.forEach((phraseEl, i) => {
      if (!phraseEl || i === activeIndex || i === prevIndex) return
      const chars = phraseEl.querySelectorAll<HTMLSpanElement>("[data-char]")
      gsap.killTweensOf(chars)
      gsap.set(chars, { opacity: 0 })
    })

    const outEl = phraseRefs.current[prevIndex]
    const inEl = phraseRefs.current[activeIndex]

    if (outEl) {
      const outChars = Array.from(outEl.querySelectorAll<HTMLSpanElement>("[data-char]"))
      gsap.killTweensOf(outChars)
      gsap.to(outChars, {
        opacity: 0,
        yPercent: -36,
        scale: 0.62,
        rotation: () => gsap.utils.random(-8, 8, 1),
        fontWeight: 800,
        duration: 0.3,
        stagger: 0.02,
        ease: "power2.in",
        overwrite: "auto",
      })
    }

    if (inEl) {
      const inChars = Array.from(inEl.querySelectorAll<HTMLSpanElement>("[data-char]"))
      gsap.killTweensOf(inChars)
      gsap.set(inChars, {
        opacity: 0,
        yPercent: 26,
        scale: 0.62,
        rotation: () => gsap.utils.random(-8, 8, 1),
        color: "#8e8e93",
        fontWeight: 800,
      })

      const tl = gsap.timeline()
      activeTlRef.current = tl
      tl.to(inChars, {
        opacity: 1,
        yPercent: 0,
        scale: 1,
        rotation: 0,
        fontWeight: 600,
        duration: 0.6,
        stagger: 0.02,
        delay: 0.16,
        ease: "power3.out",
        overwrite: "auto",
      }).to(
        inChars,
        {
          color: "#1c1c1e",
          duration: 0.48,
          stagger: 0.02,
          ease: "power2.out",
        },
        "<0.05",
      )
    }

    return () => {
      activeTlRef.current?.kill()
      activeTlRef.current = null
    }
  }, [activeIndex, prevIndex, reducedMotion])

  return (
    <span className="relative inline-grid max-w-full align-baseline">
      {phrases.map((phrase, phraseIdx) => {
        const isInitial = phraseIdx === activeIndex && prevIndex === null
        const words = splitWords(phrase)
        return (
          <span
            key={phrase}
            ref={(el) => {
              phraseRefs.current[phraseIdx] = el
            }}
            className="col-start-1 row-start-1 inline-block"
            aria-hidden={phraseIdx !== activeIndex}
          >
            {words.map((word, wordIdx) => (
              <span key={`${phrase}-w-${String(wordIdx)}`} className="inline-block whitespace-nowrap">
                {Array.from(word).map((ch, charIdx) => (
                  <span
                    key={`${phrase}-${String(wordIdx)}-${String(charIdx)}`}
                    data-char=""
                    className="inline-block will-change-[transform,opacity,color]"
                    style={{
                      transformOrigin: "center 72%",
                      opacity: isInitial ? 1 : 0,
                    }}
                  >
                    {ch}
                  </span>
                ))}
                {wordIdx < words.length - 1 ? (
                  <span
                    data-char=""
                    className="inline-block"
                    style={{ opacity: isInitial ? 1 : 0 }}
                  >
                    {"\u00A0"}
                  </span>
                ) : null}
              </span>
            ))}
          </span>
        )
      })}
    </span>
  )
}

export function HeroSection() {
  const { lang, t } = useLang()
  const sectionRef = useRef<HTMLElement | null>(null)
  const inView = useInView(sectionRef, "120px 0px")
  const reducedMotion = usePrefersReducedMotion()

  const [gridMode, setGridMode] = useState<GridMode>(detectGridMode)
  const [titleState, setTitleState] = useState<{
    readonly lang: string
    readonly current: number
    readonly prev: number | null
  }>({ lang, current: 0, prev: null })

  const phrases = useMemo(
    () => (lang === "es" ? HERO_PHRASES_ES : HERO_PHRASES_EN),
    [lang],
  )

  useEffect(() => {
    const mqDesktop = window.matchMedia("(min-width: 1024px)")
    const mqTablet = window.matchMedia("(min-width: 640px)")
    const update = () => {
      const next: GridMode = mqDesktop.matches ? "desktop" : mqTablet.matches ? "tablet" : "mobile"
      setGridMode(next)
    }
    mqDesktop.addEventListener("change", update)
    mqTablet.addEventListener("change", update)
    return () => {
      mqDesktop.removeEventListener("change", update)
      mqTablet.removeEventListener("change", update)
    }
  }, [])

  const activeIndex = titleState.lang === lang ? titleState.current : 0
  const prevIndex = titleState.lang === lang ? titleState.prev : null

  const handleGridStep = useCallback(
    (stepCount: number) => {
      if (reducedMotion || stepCount % 3 !== 0) return
      const count = lang === "es" ? HERO_PHRASES_ES.length : HERO_PHRASES_EN.length
      setTitleState((prev) => {
        const cur = prev.lang === lang ? prev.current : 0
        return {
          lang,
          prev: cur,
          current: (cur + 1) % count,
        }
      })
    },
    [lang, reducedMotion],
  )

  return (
    <section
      ref={sectionRef}
      id="hero"
      className="relative flex min-h-[100lvh] flex-col overflow-x-clip bg-[#ffffff] pt-[calc(var(--nav-space)+36px)] pb-[calc(var(--u)*56)] max-lg:min-h-0 max-lg:pb-[calc(var(--u)*44)]"
    >
      <div className="loopsii-container flex grow flex-col">
        {/* Top editorial split */}
        <div className="loopsii-main-grid relative border-b border-[#e5e5e5] pb-[calc(var(--u)*32)] max-lg:gap-y-[calc(var(--u)*24)] max-sm:gap-y-[calc(var(--u)*18)]">
          <h1 className="sr-only">
            {t(
              "Mango Harness — One workspace for your persistent bots, bot groups, and scheduled tasks",
              "Mango Harness — Un espacio para tus bots persistentes, grupos de bots y tareas programadas",
            )}
          </h1>

          {/* Left giant Geist kinetic headline */}
          <div
            className="loopsii-h1 col-span-12 flex flex-col text-[#1c1c1e] lg:col-span-7"
            aria-hidden="true"
          >
            <span>{t("One workspace for", "Un espacio para")}</span>
            <span className="flex flex-wrap items-baseline gap-x-[0.22em]">
              {lang === "en" ? <span>your</span> : null}
              <KineticHeadline
                key={lang}
                phrases={phrases}
                activeIndex={activeIndex}
                prevIndex={prevIndex}
                reducedMotion={reducedMotion}
              />
            </span>
          </div>

          {/* Right editorial lead & prominent monochrome CTAs */}
          <div className="col-span-12 flex flex-col justify-end gap-[calc(var(--u)*20)] lg:col-span-5 lg:pl-[calc(var(--u)*28)]">
            <p className="max-w-[38ch] text-[clamp(15.5px,calc(19*var(--u)),21px)] leading-[1.38] font-medium tracking-[-0.02em] text-[#1c1c1e]">
              {t(
                "Persistent bots, nested bot groups, per-bot watchers, recurring schedules, and floating deployed agents — synced locally across macOS, Linux, and iPhone over Tailscale.",
                "Bots persistentes, grupos anidados, watchers por bot, tareas programadas y agentes desplegados flotantes — sincronizados localmente en macOS, Linux y iPhone por Tailscale.",
              )}
            </p>

            <div className="flex flex-wrap items-center gap-[calc(var(--u)*12)]">
              <LoopsiiButton href={RELEASES_URL} external variant="default" size="md">
                {t("Download Latest Release", "Descargar última versión")}
              </LoopsiiButton>

              <a
                href={TESTFLIGHT_URL}
                target="_blank"
                rel="noopener noreferrer"
                className="group inline-flex min-h-[46px] items-center gap-2 rounded-full border border-[#e5e5e5] bg-[#ffffff] px-[clamp(20px,calc(var(--u)*24),26px)] py-[clamp(12px,calc(var(--u)*15),16px)] font-sans text-[clamp(14px,calc(var(--u)*15.5),16.5px)] leading-none font-medium tracking-[-0.015em] text-[#1c1c1e] transition-colors duration-200 hover:border-[#1c1c1e] hover:bg-[#f5f5f3] focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-[#1c1c1e]"
              >
                <svg
                  className="size-[15px] shrink-0 text-[#1c1c1e]"
                  viewBox="0 0 16 16"
                  fill="none"
                  aria-hidden="true"
                >
                  <rect
                    x="4"
                    y="1.25"
                    width="8"
                    height="13.5"
                    rx="2"
                    stroke="currentColor"
                    strokeWidth="1.4"
                  />
                  <line
                    x1="6.75"
                    y1="12.25"
                    x2="9.25"
                    y2="12.25"
                    stroke="currentColor"
                    strokeWidth="1.3"
                    strokeLinecap="round"
                  />
                </svg>
                <span>{t("iPhone TestFlight", "iPhone en TestFlight")}</span>
                <svg
                  className="size-[11px] shrink-0 text-[#6e6e73] transition-transform duration-200 group-hover:translate-x-[1.5px] group-hover:-translate-y-[1.5px] group-hover:text-[#1c1c1e]"
                  viewBox="0 0 11 11"
                  fill="none"
                  aria-hidden="true"
                >
                  <path
                    d="M1.2 9.8L9.8 1.2M9.8 1.2H2.8M9.8 1.2V8.2"
                    stroke="currentColor"
                    strokeWidth="1.5"
                    strokeLinecap="round"
                    strokeLinejoin="round"
                  />
                </svg>
              </a>
            </div>

            <div className="flex flex-wrap items-center gap-x-3 gap-y-1 font-mono text-[11px] tracking-[0.06em] text-[#6e6e73] uppercase">
              <span>v0.1.3</span>
              <span aria-hidden="true">·</span>
              <span>macOS · Linux · iOS</span>
              <span aria-hidden="true">·</span>
              <a
                href={GITHUB_URL}
                target="_blank"
                rel="noopener noreferrer"
                className="underline decoration-[#d4d4d4] underline-offset-4 transition-colors hover:text-[#1c1c1e] hover:decoration-[#1c1c1e]"
              >
                GitHub ↗
              </a>
            </div>
          </div>
        </div>

        {/* Bottom architectural frame with floating Fold avatars directly on #ffffff */}
        <div className="loopsii-main-grid relative grow items-end pt-[calc(var(--u)*52)] max-sm:pt-[calc(var(--u)*44)]">
          <div className="relative col-span-12 self-end lg:col-span-10 lg:col-start-2">
            {/* Full-width horizontal & vertical 1px #e5e5e5 framing hairlines */}
            <div aria-hidden="true" className="pointer-events-none absolute inset-0">
              <div className="absolute -top-px -right-[100vw] -left-[100vw] h-px bg-[#e5e5e5]" />
              <div className="absolute -right-[100vw] -bottom-px -left-[100vw] h-px bg-[#e5e5e5]" />
              <div className="absolute -top-[calc(var(--u)*52)] -bottom-[calc(var(--u)*56)] -left-px w-px bg-[#e5e5e5]" />
              <div className="absolute -top-[calc(var(--u)*52)] -right-px -bottom-[calc(var(--u)*56)] w-px bg-[#e5e5e5]" />
            </div>

            {/* 4 crisp #1c1c1e 6×6px corner registration squares & Geist Mono corner micro-labels */}
            <div aria-hidden="true" className="pointer-events-none absolute inset-0 z-10">
              {/* Top-left */}
              <div className="absolute -top-[0.5px] -left-[0.5px] -translate-x-1/2 -translate-y-1/2">
                <div className="size-[6px] bg-[#1c1c1e]" />
                <span className="loopsii-label absolute right-[12px] bottom-[12px] whitespace-nowrap text-[#6e6e73] max-lg:right-auto max-lg:left-[12px] max-sm:text-[9.5px] max-sm:tracking-[0.04em]">
                  {t("BOTS", "BOTS")}
                </span>
              </div>

              {/* Top-right */}
              <div className="absolute -top-[0.5px] -right-[0.5px] translate-x-1/2 -translate-y-1/2">
                <div className="size-[6px] bg-[#1c1c1e]" />
                <span className="loopsii-label absolute bottom-[12px] left-[12px] whitespace-nowrap text-[#6e6e73] max-lg:right-[12px] max-lg:left-auto max-sm:text-[9.5px] max-sm:tracking-[0.04em]">
                  {t("BOT GROUPS", "GRUPOS DE BOTS")}
                </span>
              </div>

              {/* Bottom-right */}
              <div className="absolute -right-[0.5px] -bottom-[0.5px] translate-x-1/2 translate-y-1/2">
                <div className="size-[6px] bg-[#1c1c1e]" />
                <span className="loopsii-label absolute top-[12px] left-[12px] whitespace-nowrap text-[#6e6e73] max-lg:right-[12px] max-lg:left-auto max-sm:text-[9.5px] max-sm:tracking-[0.04em]">
                  {t("SCHEDULES & WATCHERS", "HORARIOS Y WATCHERS")}
                </span>
              </div>

              {/* Bottom-left */}
              <div className="absolute -bottom-[0.5px] -left-[0.5px] -translate-x-1/2 translate-y-1/2">
                <div className="size-[6px] bg-[#1c1c1e]" />
                <span className="loopsii-label absolute top-[12px] right-[12px] whitespace-nowrap text-[#6e6e73] max-lg:right-auto max-lg:left-[12px] max-sm:text-[9.5px] max-sm:tracking-[0.04em]">
                  {t("JOURNEYS & MCP", "JOURNEYS Y MCP")}
                </span>
              </div>
            </div>

            {/* Responsive living Fold avatar grid */}
            <HeroAvatarGrid
              key={gridMode}
              mode={gridMode}
              active={inView}
              reducedMotion={reducedMotion}
              onStep={handleGridStep}
            />
          </div>
        </div>
      </div>
    </section>
  )
}
