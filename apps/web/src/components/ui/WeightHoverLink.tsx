import { useEffect, useMemo, useRef, useState, type MouseEventHandler } from "react"
import { cn } from "@/lib/cn"
import { ensureGsap, usePrefersReducedMotion } from "@/lib/motion"

export interface WeightHoverLinkProps {
  readonly href: string
  readonly children: string
  readonly external?: boolean
  readonly onClick?: MouseEventHandler<HTMLAnchorElement>
  readonly className?: string
  readonly ariaLabel?: string
  readonly baseWeight?: number
  readonly maxWeight?: number
  readonly tabIndex?: number
}

const FALLOFF_RATIO = 0.9

interface CharController {
  readonly el: HTMLSpanElement
  readonly setWeight: (value: number) => gsap.core.Tween
}

export function WeightHoverLink({
  href,
  children,
  external = false,
  onClick,
  className,
  ariaLabel,
  baseWeight = 500,
  maxWeight = 850,
  tabIndex,
}: WeightHoverLinkProps) {
  const prefersReducedMotion = usePrefersReducedMotion()
  const linkRef = useRef<HTMLAnchorElement | null>(null)
  const charRefs = useRef<(HTMLSpanElement | null)[]>([])
  const [canHover, setCanHover] = useState<boolean>(() => {
    if (typeof window === "undefined") return false
    return window.matchMedia("(hover: hover) and (pointer: fine)").matches
  })

  useEffect(() => {
    const mq = window.matchMedia("(hover: hover) and (pointer: fine)")
    const onChange = () => {
      setCanHover(mq.matches)
    }
    mq.addEventListener("change", onChange)
    return () => {
      mq.removeEventListener("change", onChange)
    }
  }, [])

  const interactive = canHover && !prefersReducedMotion
  const chars = useMemo(() => Array.from(children), [children])
  const label = ariaLabel ?? children

  useEffect(() => {
    const link = linkRef.current
    if (!link || !interactive) return

    const gsap = ensureGsap()
    let controllers: CharController[] = []
    let disposed = false

    const build = () => {
      if (disposed || link.offsetWidth === 0) return

      const activeChars = charRefs.current
        .slice(0, chars.length)
        .filter((el): el is HTMLSpanElement => el !== null)

      for (const el of activeChars) {
        el.style.width = ""
        el.style.fontVariationSettings = `'wght' ${String(baseWeight)}`
      }

      const widths = activeChars.map((el) => el.getBoundingClientRect().width)

      controllers = activeChars.map((el, idx) => {
        const w = widths[idx]
        if (w !== undefined && w > 0) {
          el.style.width = `${w.toFixed(2)}px`
        }
        el.style.textAlign = "center"
        const state = { weight: baseWeight }
        const to = gsap.quickTo(state, "weight", {
          duration: 0.3,
          ease: "power2.out",
          onUpdate: () => {
            el.style.fontVariationSettings = `'wght' ${state.weight.toFixed(1)}`
          },
        })
        return { el, setWeight: to }
      })
    }

    const onMove = (event: PointerEvent) => {
      if (controllers.length === 0) return
      const radius = Math.max(link.offsetWidth * FALLOFF_RATIO, 1)
      for (const ctrl of controllers) {
        const rect = ctrl.el.getBoundingClientRect()
        const dist = Math.hypot(
          event.clientX - rect.left - rect.width / 2,
          event.clientY - rect.top - rect.height / 2,
        )
        const influence = Math.max(0, 1 - dist / radius)
        ctrl.setWeight(baseWeight + (maxWeight - baseWeight) * influence)
      }
    }

    const onLeave = () => {
      for (const ctrl of controllers) {
        ctrl.setWeight(baseWeight)
      }
    }

    build()

    if ("fonts" in document) {
      void document.fonts.ready.then(() => {
        if (!disposed) build()
      })
    }

    const resizeObserver =
      typeof ResizeObserver !== "undefined"
        ? new ResizeObserver(() => {
            build()
          })
        : null
    resizeObserver?.observe(link)

    link.addEventListener("pointerenter", onMove)
    link.addEventListener("pointermove", onMove)
    link.addEventListener("pointerleave", onLeave)
    link.addEventListener("blur", onLeave)

    return () => {
      disposed = true
      resizeObserver?.disconnect()
      link.removeEventListener("pointerenter", onMove)
      link.removeEventListener("pointermove", onMove)
      link.removeEventListener("pointerleave", onLeave)
      link.removeEventListener("blur", onLeave)
      controllers = []
    }
  }, [interactive, chars, baseWeight, maxWeight])

  return (
    <a
      ref={linkRef}
      href={href}
      target={external ? "_blank" : undefined}
      rel={external ? "noopener noreferrer" : undefined}
      onClick={onClick}
      aria-label={interactive ? label : ariaLabel}
      tabIndex={tabIndex}
      className={cn(
        "inline-block whitespace-nowrap font-sans no-underline transition-opacity duration-200 focus-visible:outline-2 focus-visible:outline-offset-4 focus-visible:outline-current",
        !interactive && "hover:opacity-65",
        className,
      )}
      style={{
        fontWeight: baseWeight,
        fontVariationSettings: `'wght' ${String(baseWeight)}`,
      }}
    >
      {interactive ? (
        <span aria-hidden="true" className="inline-flex items-baseline">
          {chars.map((ch, idx) => (
            <span
              key={`${String(idx)}-${ch}`}
              ref={(el) => {
                charRefs.current[idx] = el
              }}
              className="inline-block will-change-[font-variation-settings]"
            >
              {ch === " " ? "\u00A0" : ch}
            </span>
          ))}
        </span>
      ) : (
        children
      )}
    </a>
  )
}
