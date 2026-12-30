import { useEffect, useMemo, useRef, type MouseEventHandler } from "react"
import { cn } from "@/lib/cn"
import { ensureGsap, usePrefersReducedMotion } from "@/lib/motion"

export type LoopsiiButtonVariant =
  | "default"
  | "inverse"
  | "onLime"
  | "fullWidth"
  | "reversed"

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

// Exact 48-point -44.8deg tilted ellipse clip-path from Loopsii CSS
const TILTED_ELLIPSE_CLIP =
  "polygon(88.65% 68.6%,84.22% 74.48%,79.21% 79.95%,73.71% 84.91%,67.82% 89.26%,61.64% 92.94%,55.26% 95.89%,48.8% 98.05%,42.38% 99.39%,36.1% 99.88%,30.06% 99.51%,24.38% 98.3%,19.14% 96.26%,14.45% 93.43%,10.37% 89.85%,6.98% 85.59%,4.34% 80.72%,2.49% 75.32%,1.46% 69.49%,1.28% 63.32%,1.93% 56.93%,3.42% 50.41%,5.72% 43.89%,8.79% 37.47%,12.57% 31.26%,17% 25.37%,22.01% 19.9%,27.51% 14.95%,33.4% 10.6%,39.59% 6.91%,45.97% 3.97%,52.42% 1.81%,58.85% .47%,65.13% 0%,71.16% .34%,76.85% 1.56%,82.08% 3.6%,86.78% 6.43%,90.86% 10.01%,94.24% 14.27%,96.89% 19.14%,98.74% 24.54%,99.76% 30.37%,99.95% 36.53%,99.29% 42.93%,97.8% 49.45%,95.5% 55.97%,92.44% 62.39%)"

// Exact 5-layer slanted parallelogram wipe clip formula from Loopsii CSS
const SLANTED_WIPE_CLIP =
  "polygon(calc(var(--next, 0) * 100% - 1px) 0%, calc(var(--progress, 0) * 100%) 0%, calc(var(--progress, 0) * 120%) 100%, calc(var(--next, 0) * 120% - 1px) 100%)"

const WIPE_COLORS_DEFAULT = ["#aac2aa", "#bce6fa", "#f3bd77", "#c4f041"] as const
const WIPE_COLORS_ON_LIME = ["#aac2aa", "#bce6fa", "#f3bd77", "#ffffff"] as const

const NE_ARROW_PATH = "M1.2 9.8L9.8 1.2M9.8 1.2H2.8M9.8 1.2V8.2"

const SIZE_CLASSES: Record<
  LoopsiiButtonSize,
  {
    readonly pill: string
    readonly text: string
    readonly icon: string
    readonly minH: string
    readonly fullBar: string
  }
> = {
  sm: {
    pill: "px-5 py-2.5",
    text: "text-[14px] leading-none",
    icon: "w-[10px] h-[10px]",
    minH: "min-h-[38px]",
    fullBar: "h-[52px] px-6",
  },
  md: {
    pill: "px-[clamp(22px,calc(var(--spacing)*30),32px)] py-[clamp(13px,calc(var(--spacing)*18),19px)]",
    text: "text-[clamp(14px,calc(var(--spacing)*16),17px)] leading-none",
    icon: "w-[11px] h-[11px]",
    minH: "min-h-[46px]",
    fullBar: "h-[64px] px-[clamp(24px,calc(var(--spacing)*40),40px)]",
  },
  lg: {
    pill: "px-[clamp(26px,calc(var(--spacing)*36),38px)] py-[clamp(15px,calc(var(--spacing)*20),22px)]",
    text: "text-[clamp(15px,calc(var(--spacing)*18),20px)] leading-none",
    icon: "w-[12px] h-[12px]",
    minH: "min-h-[54px]",
    fullBar: "h-[72px] px-[clamp(28px,calc(var(--spacing)*44),44px)]",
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
  const pillRef = useRef<HTMLSpanElement | null>(null)
  const arrowRef = useRef<HTMLSpanElement | null>(null)
  const arrowOutRef = useRef<SVGSVGElement | null>(null)
  const arrowInRef = useRef<SVGSVGElement | null>(null)
  const textRef = useRef<HTMLSpanElement | null>(null)
  const charRefs = useRef<(HTMLSpanElement | null)[]>([])
  const pillLayerRefs = useRef<(HTMLSpanElement | null)[]>([])
  const arrowLayerRefs = useRef<(HTMLSpanElement | null)[]>([])

  const isFullWidth = variant === "fullWidth"
  const isInverse = variant === "inverse"
  const isOnLime = variant === "onLime"
  const isReversed = variant === "reversed"

  const wipeColors = isOnLime ? WIPE_COLORS_ON_LIME : WIPE_COLORS_DEFAULT
  const sizeSpec = SIZE_CLASSES[size]

  const chars = useMemo(() => Array.from(children), [children])
  const label = ariaLabel ?? children

  useEffect(() => {
    const root = rootRef.current
    if (!root) return

    const gsap = ensureGsap()
    const canHover = getHoverFinePointer()
    const shouldAnimate = canHover && !prefersReducedMotion

    const pillEl = pillRef.current
    const arrowEl = arrowRef.current
    const textEl = textRef.current
    const arrowOut = arrowOutRef.current
    const arrowIn = arrowInRef.current

    const syncGeometry = () => {
      const rootRect = root.getBoundingClientRect()
      if (rootRect.width <= 0 || rootRect.height <= 0) return

      const rootWidth = rootRect.width
      const rootHeight = rootRect.height

      root.style.setProperty("--width", `${rootWidth.toFixed(2)}px`)
      root.style.setProperty("--height", `${(rootHeight / 2).toFixed(2)}px`)

      if (!isFullWidth && arrowEl) {
        const badgeHeight = pillEl ? pillEl.getBoundingClientRect().height : rootHeight
        const badgeWidth = Math.max(32, (badgeHeight * 51) / 60)
        arrowEl.style.width = `${badgeWidth.toFixed(2)}px`
        arrowEl.style.height = `${badgeHeight.toFixed(2)}px`
        root.style.setProperty("--arrowSize", `${badgeWidth.toFixed(2)}px`)

        const updatedRootRect = root.getBoundingClientRect()
        const arrowRect = arrowEl.getBoundingClientRect()
        const arrowOffset = -(arrowRect.left - updatedRootRect.left)
        arrowEl.style.setProperty("--layer-left", `${arrowOffset.toFixed(2)}px`)
        arrowEl.style.setProperty("--layer-width", `${(updatedRootRect.width + 3).toFixed(2)}px`)

        if (pillEl) {
          const pillRect = pillEl.getBoundingClientRect()
          const pillOffset = -(pillRect.left - updatedRootRect.left)
          pillEl.style.setProperty("--layer-left", `${pillOffset.toFixed(2)}px`)
          pillEl.style.setProperty("--layer-width", `${(updatedRootRect.width + 3).toFixed(2)}px`)
        }
      } else {
        root.style.setProperty("--arrowSize", "0px")
        if (pillEl) {
          pillEl.style.setProperty("--layer-left", "0px")
          pillEl.style.setProperty("--layer-width", "100%")
        }
      }
    }

    const lockCharWidths = () => {
      if (!shouldAnimate) return
      const activeChars = charRefs.current.slice(0, chars.length)
      for (const el of activeChars) {
        if (!el) continue
        el.style.width = ""
        el.style.fontVariationSettings = "'wght' 600"
      }
      const widths = activeChars.map((el) => (el ? el.getBoundingClientRect().width : 0))
      activeChars.forEach((el, idx) => {
        const w = widths[idx]
        if (el && w !== undefined && w > 0) {
          el.style.width = `${w.toFixed(2)}px`
        }
      })
    }

    const resetVisuals = () => {
      const allPillLayers = pillLayerRefs.current.filter(
        (el): el is HTMLSpanElement => el !== null,
      )
      const allArrowLayers = arrowLayerRefs.current.filter(
        (el): el is HTMLSpanElement => el !== null,
      )
      allPillLayers.forEach((el, idx) => {
        el.style.setProperty("--progress", idx === 0 ? "1" : "0")
        el.style.setProperty("--next", "0")
      })
      allArrowLayers.forEach((el, idx) => {
        el.style.setProperty("--progress", idx === 0 ? "1" : "0")
        el.style.setProperty("--next", "0")
      })
      const activeChars = charRefs.current.slice(0, chars.length)
      for (const el of activeChars) {
        if (!el) continue
        el.style.setProperty("--progress", "0")
        el.style.setProperty("--enter", "0")
        el.style.setProperty("--leave", "0")
        el.style.setProperty("--deg", "0deg")
      }
      if (textEl) {
        textEl.style.setProperty("--progress", "0")
      }
      if (arrowOut) {
        gsap.set(arrowOut, { xPercent: 0, yPercent: 0, scale: 1, opacity: 1 })
      }
      if (arrowIn) {
        gsap.set(arrowIn, { xPercent: -150, yPercent: 150, scale: 0.1, opacity: 0 })
      }
    }

    syncGeometry()
    lockCharWidths()
    resetVisuals()

    let fontsCancelled = false
    if (shouldAnimate && "fonts" in document) {
      void document.fonts.ready.then(() => {
        if (!fontsCancelled) {
          syncGeometry()
          lockCharWidths()
        }
      })
    }

    let tl: gsap.core.Timeline | null = null

    if (shouldAnimate) {
      const wipeState: WipeLayerProgress[] = [
        { progress: 0 },
        { progress: 0 },
        { progress: 0 },
        { progress: 0 },
      ]

      const linkLayers = () => {
        const p0 = wipeState[0]?.progress ?? 0
        const p1 = wipeState[1]?.progress ?? 0
        const p2 = wipeState[2]?.progress ?? 0
        const p3 = wipeState[3]?.progress ?? 0
        const progresses = [1, p0, p1, p2, p3]
        const nexts = [p0, p1, p2, p3, 0]

        for (let i = 0; i < 5; i += 1) {
          const p = (progresses[i] ?? 0).toFixed(4)
          const n = (nexts[i] ?? 0).toFixed(4)
          const pillLayer = pillLayerRefs.current[i]
          const arrowLayer = arrowLayerRefs.current[i]
          if (pillLayer) {
            pillLayer.style.setProperty("--progress", p)
            pillLayer.style.setProperty("--next", n)
          }
          if (arrowLayer) {
            arrowLayer.style.setProperty("--progress", p)
            arrowLayer.style.setProperty("--next", n)
          }
        }
      }

      const activeChars = charRefs.current
        .slice(0, chars.length)
        .filter((el): el is HTMLSpanElement => el !== null)

      tl = gsap.timeline({
        paused: true,
        defaults: { ease: "expo.inOut", duration: 1 },
        onUpdate: linkLayers,
      })

      wipeState.forEach((state, idx) => {
        tl?.to(state, { progress: 1, duration: 1.5, ease: "expo.inOut" }, idx * 0.04)
      })

      if (activeChars.length > 0) {
        tl.to(
          activeChars,
          { "--progress": 1, duration: 1, ease: "expo.inOut", stagger: 0.02 },
          0.2,
        )
        activeChars.forEach((el, idx) => {
          tl?.to(
            el,
            { "--enter": 1, duration: 0.6, ease: "circ.in" },
            idx * 0.02 + 0.2,
          )
          tl?.to(
            el,
            { "--leave": 1, duration: 0.4, ease: "circ.in" },
            idx * 0.02 + 0.6,
          )
        })
      } else if (textEl) {
        tl.to(textEl, { "--progress": 1, duration: 1, ease: "expo.inOut" }, 0.2)
      }

      if (arrowOut) {
        tl.fromTo(
          arrowOut,
          { xPercent: 0, yPercent: 0, scale: 1, opacity: 1 },
          { xPercent: 150, yPercent: -150, scale: 0.1, opacity: 0, duration: 0.9, ease: "expo.inOut" },
          0,
        )
      }
      if (arrowIn) {
        tl.fromTo(
          arrowIn,
          { xPercent: -150, yPercent: 150, scale: 0.1, opacity: 0 },
          { xPercent: 0, yPercent: 0, scale: 1, opacity: 1, duration: 0.9, ease: "expo.inOut" },
          0.28,
        )
      }
    }

    const onEnter = () => {
      if (!shouldAnimate || !tl) return
      const activeChars = charRefs.current.slice(0, chars.length)
      for (const el of activeChars) {
        if (!el) continue
        const deg = gsap.utils.random(-8, 8, 2)
        el.style.setProperty("--deg", `${String(deg)}deg`)
      }
      tl.timeScale(1.25).play()
    }

    const onLeave = () => {
      if (!shouldAnimate || !tl) return
      tl.timeScale(1.25).reverse()
    }

    const resizeObserver =
      typeof ResizeObserver !== "undefined"
        ? new ResizeObserver(() => {
            syncGeometry()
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
  }, [chars, isFullWidth, prefersReducedMotion, variant, size])

  const renderWipeStack = (target: "pill" | "arrow") => {
    const refs = target === "pill" ? pillLayerRefs : arrowLayerRefs
    const baseBg = isInverse ? "var(--nav-ink, #000000)" : "#000000"

    return (
      <span aria-hidden="true" className="pointer-events-none absolute inset-0 z-0 overflow-hidden">
        <span
          ref={(el) => {
            refs.current[0] = el
          }}
          className="absolute top-0 bottom-0"
          style={{
            left: "var(--layer-left, 0px)",
            width: "var(--layer-width, 100%)",
            backgroundColor: baseBg,
            clipPath: SLANTED_WIPE_CLIP,
            transform: "translateZ(0)",
            willChange: "clip-path",
          }}
        />
        {wipeColors.map((hex, idx) => (
          <span
            key={`${target}-${hex}`}
            ref={(el) => {
              refs.current[idx + 1] = el
            }}
            className="absolute top-0 bottom-0"
            style={{
              left: "var(--layer-left, 0px)",
              width: "var(--layer-width, 100%)",
              backgroundColor: hex,
              clipPath: SLANTED_WIPE_CLIP,
              transform: "translateZ(0)",
              willChange: "clip-path",
            }}
          />
        ))}
      </span>
    )
  }

  const renderArrowIcons = () => (
    <span className={cn("relative z-10 inline-flex shrink-0 items-center justify-center overflow-hidden", sizeSpec.icon)}>
      <svg
        ref={arrowOutRef}
        viewBox="0 0 11 11"
        fill="none"
        aria-hidden="true"
        className="h-full w-full"
        style={{
          color: "var(--btn-text-start)",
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
      <svg
        ref={arrowInRef}
        viewBox="0 0 11 11"
        fill="none"
        aria-hidden="true"
        className="absolute inset-0 h-full w-full"
        style={{
          color: "#000000",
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
    </span>
  )

  const renderText = () => (
    <span
      ref={textRef}
      aria-hidden={prefersReducedMotion ? undefined : "true"}
      className={cn(
        "relative z-10 inline-flex items-center whitespace-nowrap font-sans font-semibold tracking-[-0.02em]",
        sizeSpec.text,
      )}
      style={
        prefersReducedMotion
          ? { color: "currentColor" }
          : {
              color:
                "color-mix(in srgb, var(--btn-text-start) calc(100% - var(--progress, 0) * 100%), #000000 calc(var(--progress, 0) * 100%))",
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
                  "color-mix(in srgb, var(--btn-text-start) calc(100% - var(--progress, 0) * 100%), #000000 calc(var(--progress, 0) * 100%))",
                fontVariationSettings:
                  '"wght" calc((var(--enter, 0) - var(--leave, 0)) * 200 + 600)',
                transform:
                  "scale(calc((var(--enter, 0) - var(--leave, 0)) * 0.34 + 1)) rotate(calc((var(--enter, 0) - var(--leave, 0)) * var(--deg, 0deg)))",
                transformOrigin: "center",
                willChange: "transform, font-variation-settings",
              }}
            >
              {ch === " " ? "\u00A0" : ch}
            </span>
          ))}
    </span>
  )

  const rootStyle = {
    "--btn-text-start": isInverse ? "var(--nav-label, #ffffff)" : "#ffffff",
    "--btn-ink": isInverse ? "var(--nav-ink, #000000)" : "#000000",
    "--btn-final": isOnLime ? "#ffffff" : "#c4f041",
  } as React.CSSProperties

  const reducedHoverClass = prefersReducedMotion
    ? isOnLime
      ? "hover:bg-white hover:text-black"
      : "hover:bg-[#c4f041] hover:text-black"
    : ""

  const commonClass = cn(
    "mh-btn group relative inline-flex cursor-pointer select-none items-center gap-0 rounded-full no-underline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-black",
    isInverse && "mh-btn--inverse",
    isOnLime && "mh-btn--on-lime",
    isFullWidth &&
      cn(
        "w-full justify-between overflow-hidden rounded-[20px] bg-black text-white",
        sizeSpec.fullBar,
        prefersReducedMotion && "transition-colors duration-150 hover:bg-[#c4f041] hover:text-black",
      ),
    !isFullWidth && (isReversed ? "flex-row-reverse" : "flex-row"),
    className,
  )

  const content = isFullWidth ? (
    <>
      <span
        ref={pillRef}
        className="pointer-events-none absolute inset-0 z-0 overflow-hidden rounded-[20px]"
        style={{
          backgroundColor: "var(--btn-ink)",
        }}
      >
        {!prefersReducedMotion && renderWipeStack("pill")}
      </span>
      {renderText()}
      <span className="relative z-10 inline-flex items-center justify-center">{renderArrowIcons()}</span>
    </>
  ) : (
    <>
      <span
        ref={arrowRef}
        className={cn(
          "relative z-10 inline-flex shrink-0 items-center justify-center overflow-hidden",
          isReversed ? "-ml-[2px]" : "-mr-[2px]",
          reducedHoverClass,
        )}
        style={{
          clipPath: TILTED_ELLIPSE_CLIP,
          backgroundColor: "var(--btn-ink)",
          transition: prefersReducedMotion ? "background-color 150ms ease, color 150ms ease" : undefined,
        }}
      >
        {!prefersReducedMotion && renderWipeStack("arrow")}
        {renderArrowIcons()}
      </span>

      <span
        ref={pillRef}
        className={cn(
          "relative z-0 inline-flex items-center justify-center overflow-hidden rounded-full",
          sizeSpec.pill,
          sizeSpec.minH,
          reducedHoverClass,
        )}
        style={{
          backgroundColor: "var(--btn-ink)",
          clipPath: "inset(0px round 9999px)",
          transition: prefersReducedMotion ? "background-color 150ms ease, color 150ms ease" : undefined,
        }}
      >
        {!prefersReducedMotion && renderWipeStack("pill")}
        {renderText()}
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
      className={cn(commonClass, "border-0 bg-transparent p-0")}
      style={rootStyle}
    >
      {content}
    </button>
  )
}
