import {
  useEffect,
  useMemo,
  useRef,
  type CSSProperties,
  type MouseEventHandler,
} from "react"
import { cn } from "@/lib/cn"
import { ensureGsap, usePrefersReducedMotion } from "@/lib/motion"

export type LoopsiiButtonVariant =
  | "default"
  | "inverse"
  | "secondary"
  | "fullWidth"
  | "onDark"

export type LoopsiiButtonSize = "sm" | "md" | "lg"

export interface LoopsiiButtonProps {
  readonly href?: string
  readonly onClick?: MouseEventHandler<HTMLAnchorElement | HTMLButtonElement>
  readonly external?: boolean
  readonly children: string
  readonly variant?: LoopsiiButtonVariant
  readonly size?: LoopsiiButtonSize
  readonly className?: string
  readonly ariaLabel?: string
  readonly type?: "button" | "submit" | "reset"
  readonly tabIndex?: number
}

// Diagonal parallelogram wipe aligned with the north-east arrow trajectory
const SLANTED_WIPE_CLIP =
  "polygon(calc(var(--next, 0) * 125% - 1px) 0%, calc(var(--progress, 0) * 125%) 0%, calc(var(--progress, 0) * 125% - 22%) 100%, calc(var(--next, 0) * 125% - 23%) 100%)"

const NE_ARROW_PATH = "M1.2 9.8L9.8 1.2M9.8 1.2H2.8M9.8 1.2V8.2"

interface VariantPalette {
  readonly bgStart: string
  readonly textStart: string
  readonly textEnd: string
  readonly border: string
  readonly wipe: readonly string[]
  readonly reducedHover: string
  readonly focusOutline: string
}

const VARIANT_PALETTES: Record<LoopsiiButtonVariant, VariantPalette> = {
  default: {
    bgStart: "#1c1c1e",
    textStart: "#ffffff",
    textEnd: "#1c1c1e",
    border: "#1c1c1e",
    wipe: ["#3a3a3c", "#6e6e73", "#d4d4d4", "#ffffff"],
    reducedHover: "hover:bg-white hover:text-[#1c1c1e]",
    focusOutline: "focus-visible:outline-[#1c1c1e]",
  },
  inverse: {
    bgStart: "var(--nav-ink, #1c1c1e)",
    textStart: "var(--nav-label, #ffffff)",
    textEnd: "var(--nav-ink, #1c1c1e)",
    border: "var(--nav-ink, #1c1c1e)",
    wipe: [
      "color-mix(in srgb, #e5e5e5 calc(var(--nav-inverse, 0) * 100%), #3a3a3c)",
      "color-mix(in srgb, #8e8e93 calc(var(--nav-inverse, 0) * 100%), #6e6e73)",
      "color-mix(in srgb, #3a3a3c calc(var(--nav-inverse, 0) * 100%), #d4d4d4)",
      "var(--nav-label, #ffffff)",
    ],
    reducedHover: "hover:opacity-85",
    focusOutline: "focus-visible:outline-current",
  },
  secondary: {
    bgStart: "#ffffff",
    textStart: "#1c1c1e",
    textEnd: "#1c1c1e",
    border: "#d4d4d4",
    wipe: ["#d4d4d4", "#e5e5e5", "#f5f5f3"],
    reducedHover: "hover:bg-[#f5f5f3] hover:border-[#1c1c1e]",
    focusOutline: "focus-visible:outline-[#1c1c1e]",
  },
  fullWidth: {
    bgStart: "#1c1c1e",
    textStart: "#ffffff",
    textEnd: "#1c1c1e",
    border: "#1c1c1e",
    wipe: ["#3a3a3c", "#6e6e73", "#d4d4d4", "#ffffff"],
    reducedHover: "hover:bg-white hover:text-[#1c1c1e]",
    focusOutline: "focus-visible:outline-[#1c1c1e]",
  },
  onDark: {
    bgStart: "#ffffff",
    textStart: "#1c1c1e",
    textEnd: "#ffffff",
    border: "#ffffff",
    wipe: ["#e5e5e5", "#8e8e93", "#3a3a3c", "#1c1c1e"],
    reducedHover: "hover:bg-[#1c1c1e] hover:text-white",
    focusOutline: "focus-visible:outline-white",
  },
}

const SIZE_CLASSES: Record<
  LoopsiiButtonSize,
  {
    readonly pill: string
    readonly icon: string
    readonly fullBar: string
  }
> = {
  sm: {
    pill: "h-9 px-4 gap-2 text-[13px]",
    icon: "h-[10px] w-[10px]",
    fullBar: "h-[52px] px-6 text-[14px]",
  },
  md: {
    pill: "h-12 px-6 gap-2.5 text-[15px]",
    icon: "h-[11px] w-[11px]",
    fullBar: "h-[64px] px-8 text-[16px]",
  },
  lg: {
    pill: "h-14 px-7 gap-3 text-[16px]",
    icon: "h-[12px] w-[12px]",
    fullBar: "h-[72px] px-10 text-[18px]",
  },
}

interface WipeLayerProgress {
  progress: number
}

function getHoverFinePointer(): boolean {
  if (typeof window === "undefined") return false
  return window.matchMedia("(hover: hover) and (pointer: fine)").matches
}

export function LoopsiiButton({
  href,
  onClick,
  external = false,
  children,
  variant = "default",
  size = "md",
  className,
  ariaLabel,
  type = "button",
  tabIndex,
}: LoopsiiButtonProps) {
  const prefersReducedMotion = usePrefersReducedMotion()
  const rootRef = useRef<HTMLAnchorElement | HTMLButtonElement | null>(null)
  const arrowOutRef = useRef<SVGSVGElement | null>(null)
  const arrowInRef = useRef<SVGSVGElement | null>(null)
  const textRef = useRef<HTMLSpanElement | null>(null)
  const charRefs = useRef<(HTMLSpanElement | null)[]>([])
  const layerRefs = useRef<(HTMLSpanElement | null)[]>([])

  const palette = VARIANT_PALETTES[variant]
  const sizeSpec = SIZE_CLASSES[size]
  const isFullWidth = variant === "fullWidth"
  const chars = useMemo(() => Array.from(children), [children])
  const label = ariaLabel ?? children
  const layerCount = palette.wipe.length

  useEffect(() => {
    const root = rootRef.current
    if (!root) return

    const gsap = ensureGsap()
    const shouldAnimate = getHoverFinePointer() && !prefersReducedMotion
    const arrowOut = arrowOutRef.current
    const arrowIn = arrowInRef.current
    const textEl = textRef.current

    const lockCharWidths = () => {
      if (!shouldAnimate) return
      const activeChars = charRefs.current.slice(0, chars.length)
      for (const el of activeChars) {
        if (!el) continue
        el.style.width = ""
        el.style.fontVariationSettings = "'wght' 500"
      }
      const widths = activeChars.map((el) =>
        el ? el.getBoundingClientRect().width : 0,
      )
      activeChars.forEach((el, idx) => {
        const w = widths[idx]
        if (el && w !== undefined && w > 0) {
          el.style.width = `${w.toFixed(2)}px`
        }
      })
    }

    const resetVisuals = () => {
      for (let i = 0; i < layerCount; i += 1) {
        const el = layerRefs.current[i]
        if (!el) continue
        el.style.setProperty("--progress", "0")
        el.style.setProperty("--next", "0")
        el.style.visibility = "hidden"
      }
      const activeChars = charRefs.current.slice(0, chars.length)
      for (const el of activeChars) {
        if (!el) continue
        el.style.setProperty("--progress", "0")
        el.style.setProperty("--wave", "0")
      }
      if (textEl) {
        textEl.style.setProperty("--progress", "0")
      }
      if (arrowOut) {
        gsap.set(arrowOut, { xPercent: 0, yPercent: 0, scale: 1, opacity: 1 })
      }
      if (arrowIn) {
        gsap.set(arrowIn, {
          xPercent: -140,
          yPercent: 140,
          scale: 0.25,
          opacity: 0,
        })
      }
    }

    lockCharWidths()
    resetVisuals()

    let fontsCancelled = false
    if (shouldAnimate && "fonts" in document) {
      void document.fonts.ready.then(() => {
        if (!fontsCancelled) {
          lockCharWidths()
        }
      })
    }

    let tl: gsap.core.Timeline | null = null

    if (shouldAnimate) {
      const wipeState: WipeLayerProgress[] = Array.from(
        { length: layerCount },
        () => ({ progress: 0 }),
      )

      const syncLayers = () => {
        for (let i = 0; i < layerCount; i += 1) {
          const el = layerRefs.current[i]
          if (!el) continue
          const progress = wipeState[i]?.progress ?? 0
          const next = i + 1 < layerCount ? (wipeState[i + 1]?.progress ?? 0) : 0
          el.style.setProperty("--progress", progress.toFixed(4))
          el.style.setProperty("--next", next.toFixed(4))
          el.style.visibility = progress > 0.001 ? "visible" : "hidden"
        }
      }

      const activeChars = charRefs.current
        .slice(0, chars.length)
        .filter((el): el is HTMLSpanElement => el !== null)

      tl = gsap.timeline({
        paused: true,
        defaults: { ease: "expo.inOut", duration: 0.72 },
        onUpdate: syncLayers,
      })

      wipeState.forEach((state, idx) => {
        tl?.to(
          state,
          { progress: 1, duration: 0.78, ease: "expo.inOut" },
          idx * 0.045,
        )
      })

      if (activeChars.length > 0) {
        tl.to(
          activeChars,
          {
            "--progress": 1,
            duration: 0.56,
            ease: "power3.inOut",
            stagger: 0.016,
          },
          0.09,
        )
        activeChars.forEach((el, idx) => {
          const peak = idx * 0.016 + 0.08
          tl?.to(el, { "--wave": 1, duration: 0.28, ease: "power2.out" }, peak)
          tl?.to(
            el,
            { "--wave": 0, duration: 0.34, ease: "power2.inOut" },
            peak + 0.24,
          )
        })
      } else if (textEl) {
        tl.to(
          textEl,
          { "--progress": 1, duration: 0.56, ease: "power3.inOut" },
          0.09,
        )
      }

      if (arrowOut) {
        tl.fromTo(
          arrowOut,
          { xPercent: 0, yPercent: 0, scale: 1, opacity: 1 },
          {
            xPercent: 140,
            yPercent: -140,
            scale: 0.25,
            opacity: 0,
            duration: 0.52,
            ease: "expo.inOut",
          },
          0,
        )
      }
      if (arrowIn) {
        tl.fromTo(
          arrowIn,
          { xPercent: -140, yPercent: 140, scale: 0.25, opacity: 0 },
          {
            xPercent: 0,
            yPercent: 0,
            scale: 1,
            opacity: 1,
            duration: 0.56,
            ease: "expo.inOut",
          },
          0.16,
        )
      }
    }

    const onEnter = () => {
      if (!shouldAnimate || !tl) return
      tl.timeScale(1.1).play()
    }

    const onLeave = () => {
      if (!shouldAnimate || !tl) return
      tl.timeScale(1.25).reverse()
    }

    const resizeObserver =
      typeof ResizeObserver !== "undefined"
        ? new ResizeObserver(() => {
            lockCharWidths()
          })
        : null
    resizeObserver?.observe(root)

    root.addEventListener("pointerenter", onEnter)
    root.addEventListener("pointerleave", onLeave)
    root.addEventListener("focusin", onEnter)
    root.addEventListener("focusout", onLeave)

    return () => {
      fontsCancelled = true
      resizeObserver?.disconnect()
      root.removeEventListener("pointerenter", onEnter)
      root.removeEventListener("pointerleave", onLeave)
      root.removeEventListener("focusin", onEnter)
      root.removeEventListener("focusout", onLeave)
      tl?.kill()
    }
  }, [chars, layerCount, prefersReducedMotion, variant, size])

  const rootStyle = {
    "--btn-bg-start": palette.bgStart,
    "--btn-text-start": palette.textStart,
    "--btn-text-end": palette.textEnd,
    backgroundColor: palette.bgStart,
    borderColor: palette.border,
    color: palette.textStart,
  } as CSSProperties

  const commonClass = cn(
    "mh-btn group relative inline-flex shrink-0 cursor-pointer select-none items-center justify-center overflow-hidden border font-sans font-medium leading-none tracking-[-0.015em] no-underline focus-visible:outline-2 focus-visible:outline-offset-2",
    palette.focusOutline,
    isFullWidth
      ? cn("w-full justify-between rounded-[20px]", sizeSpec.fullBar)
      : cn("rounded-full whitespace-nowrap", sizeSpec.pill),
    prefersReducedMotion &&
      cn(
        "transition-colors duration-150",
        palette.reducedHover,
      ),
    className,
  )

  const content = (
    <>
      {!prefersReducedMotion && (
        <span
          aria-hidden="true"
          className="pointer-events-none absolute inset-0 z-0 overflow-hidden"
        >
          {palette.wipe.map((color, idx) => (
            <span
              key={`${variant}-${String(idx)}`}
              ref={(el) => {
                layerRefs.current[idx] = el
              }}
              className="absolute inset-0"
              style={{
                backgroundColor: color,
                clipPath: SLANTED_WIPE_CLIP,
                transform: "translateZ(0)",
                visibility: "hidden",
                willChange: "clip-path",
              }}
            />
          ))}
        </span>
      )}

      <span
        ref={textRef}
        aria-hidden={prefersReducedMotion ? undefined : "true"}
        className="relative z-10 inline-flex items-center whitespace-nowrap"
        style={
          prefersReducedMotion
            ? { color: "currentColor" }
            : {
                color:
                  "color-mix(in srgb, var(--btn-text-start) calc(100% - var(--progress, 0) * 100%), var(--btn-text-end) calc(var(--progress, 0) * 100%))",
              }
        }
      >
        {prefersReducedMotion
          ? children
          : chars.map((ch, idx) => (
              <span
                key={`${String(idx)}-${ch}`}
                ref={(el) => {
                  charRefs.current[idx] = el
                }}
                className="inline-block text-center"
                style={{
                  color:
                    "color-mix(in srgb, var(--btn-text-start) calc(100% - var(--progress, 0) * 100%), var(--btn-text-end) calc(var(--progress, 0) * 100%))",
                  fontVariationSettings: '"wght" calc(500 + var(--wave, 0) * 180)',
                  transform:
                    "translate3d(0, calc(var(--wave, 0) * -1.2px), 0) scale(calc(1 + var(--wave, 0) * 0.06))",
                  transformOrigin: "center",
                  willChange: "transform, font-variation-settings",
                }}
              >
                {ch === " " ? "\u00A0" : ch}
              </span>
            ))}
      </span>

      <span
        aria-hidden="true"
        className={cn(
          "relative z-10 inline-flex shrink-0 items-center justify-center overflow-hidden",
          sizeSpec.icon,
        )}
      >
        <svg
          ref={arrowOutRef}
          viewBox="0 0 11 11"
          fill="none"
          aria-hidden="true"
          className="h-full w-full"
          style={{
            color: prefersReducedMotion ? "currentColor" : "var(--btn-text-start)",
            transformOrigin: "center",
          }}
        >
          <path
            d={NE_ARROW_PATH}
            stroke="currentColor"
            strokeWidth={1.6}
            strokeLinecap="round"
            strokeLinejoin="round"
          />
        </svg>
        {!prefersReducedMotion && (
          <svg
            ref={arrowInRef}
            viewBox="0 0 11 11"
            fill="none"
            aria-hidden="true"
            className="absolute inset-0 h-full w-full"
            style={{
              color: "var(--btn-text-end)",
              opacity: 0,
              transformOrigin: "center",
            }}
          >
            <path
              d={NE_ARROW_PATH}
              stroke="currentColor"
              strokeWidth={1.6}
              strokeLinecap="round"
              strokeLinejoin="round"
            />
          </svg>
        )}
      </span>
    </>
  )

  if (href) {
    return (
      <a
        ref={(el) => {
          rootRef.current = el
        }}
        href={href}
        target={external ? "_blank" : undefined}
        rel={external ? "noopener noreferrer" : undefined}
        onClick={onClick}
        aria-label={label}
        tabIndex={tabIndex}
        className={commonClass}
        style={rootStyle}
      >
        {content}
      </a>
    )
  }

  return (
    <button
      ref={(el) => {
        rootRef.current = el
      }}
      type={type}
      onClick={onClick}
      aria-label={label}
      tabIndex={tabIndex}
      className={commonClass}
      style={rootStyle}
    >
      {content}
    </button>
  )
}
