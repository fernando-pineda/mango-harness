import { useEffect, useLayoutEffect, useRef } from "react"
import { MangoFoldAvatar } from "@/components/avatars"
import { useLang } from "@/i18n/lang"
import {
  ensureGsap,
  ScrollTrigger,
  useInView,
  usePrefersReducedMotion,
} from "@/lib/motion"

interface PillCopy {
  readonly id: string
  readonly en: string
  readonly es: string
}

const DISTRACTION_PILLS: readonly PillCopy[] = [
  { id: "terminal", en: "Which terminal ran that?", es: "¿Qué terminal corrió eso?" },
  { id: "compact", en: "Lost context after compact", es: "Contexto perdido al compactar" },
  { id: "screenshots", en: "Copy-pasting screenshots", es: "Copiando y pegando capturas" },
  { id: "worktrees", en: "Orphaned worktrees", es: "Worktrees huérfanos" },
  { id: "cron", en: "Disconnected cron scripts", es: "Scripts cron desconectados" },
  { id: "mobile", en: "No mobile visibility", es: "Sin visibilidad en móvil" },
  { id: "mcp", en: "Scattered MCP keys", es: "Claves MCP dispersas" },
  { id: "limits", en: "Stale provider limits", es: "Límites de proveedor viejos" },
  { id: "prs", en: "Manual PR checks", es: "Revisiones de PR manuales" },
  { id: "mistakes", en: "Repeated mistakes", es: "Errores repetidos" },
  { id: "tab", en: "One more tab", es: "Una pestaña más" },
]

function getNavbarBounds(): { top: number; bottom: number } {
  if (typeof document === "undefined") {
    return { top: 20, bottom: 96 }
  }
  const nav = document.querySelector(".mh-nav-body")
  if (nav) {
    const rect = nav.getBoundingClientRect()
    if (rect.height > 0) {
      return { top: rect.top, bottom: rect.bottom }
    }
  }
  return { top: 20, bottom: 96 }
}

function setNavInverse(value: number): void {
  const clamped = Math.max(0, Math.min(1, value))
  document.documentElement.style.setProperty("--nav-inverse", clamped.toFixed(3))
}

export function DistractionSection() {
  const { lang, t } = useLang()
  const reducedMotion = usePrefersReducedMotion()

  const sectionRef = useRef<HTMLElement | null>(null)
  const wrapperRef = useRef<HTMLDivElement | null>(null)
  const titleWrapRef = useRef<HTMLDivElement | null>(null)
  const lineTopRef = useRef<HTMLParagraphElement | null>(null)
  const lineBottomRef = useRef<HTMLParagraphElement | null>(null)
  const parenLeftRef = useRef<HTMLSpanElement | null>(null)
  const parenRightRef = useRef<HTMLSpanElement | null>(null)
  const tagsWrapRef = useRef<HTMLDivElement | null>(null)
  const pillRefs = useRef<(HTMLSpanElement | null)[]>([])

  const hTopRef = useRef<HTMLDivElement | null>(null)
  const hBottomRef = useRef<HTMLDivElement | null>(null)
  const vLeftRef = useRef<HTMLDivElement | null>(null)
  const vRightRef = useRef<HTMLDivElement | null>(null)
  const dotTLRef = useRef<HTMLDivElement | null>(null)
  const dotTRRef = useRef<HTMLDivElement | null>(null)
  const dotBRRef = useRef<HTMLDivElement | null>(null)
  const dotBLRef = useRef<HTMLDivElement | null>(null)

  const inView = useInView(sectionRef, "160px 0px")

  // Ensure initial visual state matches reduced-motion preference before first paint
  useLayoutEffect(() => {
    const wrapper = wrapperRef.current
    if (!wrapper) return
    if (reducedMotion) {
      wrapper.style.setProperty("--intro", "1")
      wrapper.style.setProperty("--leave", "0")
    } else {
      wrapper.style.setProperty("--intro", "0")
      wrapper.style.setProperty("--leave", "0")
    }
  }, [reducedMotion])

  useEffect(() => {
    const section = sectionRef.current
    const wrapper = wrapperRef.current
    const titleWrap = titleWrapRef.current
    const lineTop = lineTopRef.current
    const lineBottom = lineBottomRef.current
    const parenLeft = parenLeftRef.current
    const parenRight = parenRightRef.current
    const tagsWrap = tagsWrapRef.current
    const hTop = hTopRef.current
    const hBottom = hBottomRef.current
    const vLeft = vLeftRef.current
    const vRight = vRightRef.current
    const dotTL = dotTLRef.current
    const dotTR = dotTRRef.current
    const dotBR = dotBRRef.current
    const dotBL = dotBLRef.current

    if (
      !section ||
      !wrapper ||
      !titleWrap ||
      !lineTop ||
      !lineBottom ||
      !parenLeft ||
      !parenRight ||
      !tagsWrap ||
      !hTop ||
      !hBottom ||
      !vLeft ||
      !vRight ||
      !dotTL ||
      !dotTR ||
      !dotBR ||
      !dotBL
    ) {
      return
    }

    const gsap = ensureGsap()
    const pills = pillRefs.current.filter((el): el is HTMLSpanElement => el !== null)
    const isMobile = window.matchMedia("(max-width: 479px)").matches
    const isTouch = window.matchMedia("(pointer: coarse)").matches
    const scrubVal: boolean | number = isTouch ? 0.1 : true

    const ctx = gsap.context(() => {
      // Smooth navbar inversion while dark frame overlaps fixed pill nav
      const navScale = 1.05
      const navMargin = 40
      const setupNavScroll = () => {
        const vh = window.innerHeight
        const { top, bottom } = getNavbarBounds()
        const mapBottom = (y: number) => vh - (vh - y) / navScale

        ScrollTrigger.create({
          trigger: section,
          start: `top ${String((bottom + navMargin) / navScale)}px`,
          end: `top ${String(Math.max(0, (top - navMargin) / navScale))}px`,
          onUpdate: (self) => {
            setNavInverse(self.progress)
          },
          onLeave: () => {
            setNavInverse(1)
          },
          onLeaveBack: () => {
            setNavInverse(0)
          },
        })

        ScrollTrigger.create({
          trigger: section,
          start: `bottom ${String(mapBottom(bottom + navMargin))}px`,
          end: `bottom ${String(mapBottom(top - navMargin))}px`,
          onUpdate: (self) => {
            setNavInverse(1 - self.progress)
          },
          onLeave: () => {
            setNavInverse(0)
          },
          onLeaveBack: () => {
            setNavInverse(1)
          },
        })
      }

      setupNavScroll()

      const applyFinalExpandedLayout = () => {
        const padX = isMobile ? 20 : Math.min(window.innerWidth * 0.04, 72)
        const boxRect = titleWrap.getBoundingClientRect()
        const tagsRect = tagsWrap.getBoundingClientRect()
        const firstPill = pills[0]
        const lastPill = pills[pills.length - 1]
        const parenGap = isMobile ? 8 : 20
        const fontPx = parseFloat(window.getComputedStyle(parenLeft).fontSize) || 64

        const targetW = Math.max(boxRect.width, window.innerWidth - padX * 2)
        const targetH = Math.min(
          window.innerHeight - (isMobile ? 96 : 120),
          Math.max(
            boxRect.height,
            tagsRect.height +
              lineTop.offsetHeight +
              lineBottom.offsetHeight +
              (isMobile ? 76 : 112),
          ),
        )

        const dx = Math.max(0, (targetW - boxRect.width) / 2)
        const dy = Math.max(0, (targetH - boxRect.height) / 2)

        const pLeftRect = parenLeft.getBoundingClientRect()
        const pRightRect = parenRight.getBoundingClientRect()
        const firstRect = firstPill ? firstPill.getBoundingClientRect() : tagsRect
        const lastRect = lastPill ? lastPill.getBoundingClientRect() : tagsRect

        const leftEndX =
          firstRect.left - pLeftRect.left - pLeftRect.width - parenGap
        const leftEndY = -tagsRect.height / 2 + fontPx * 0.36
        const rightEndX = lastRect.right + parenGap - pRightRect.left
        const rightEndY = tagsRect.height / 2 - fontPx * 0.36

        return { dx, dy, leftEndX, leftEndY, rightEndX, rightEndY }
      }

      // Reset inline transforms before measuring
      const resetTargets = [
        lineTop,
        lineBottom,
        parenLeft,
        parenRight,
        hTop,
        hBottom,
        vLeft,
        vRight,
        dotTL,
        dotTR,
        dotBR,
        dotBL,
      ]
      gsap.set(resetTargets, { x: 0, y: 0, force3D: true })

      const dims = applyFinalExpandedLayout()

      if (reducedMotion) {
        wrapper.style.setProperty("--intro", "1")
        wrapper.style.setProperty("--leave", "0")
        gsap.set(lineTop, { x: -dims.dx, y: -dims.dy })
        gsap.set(lineBottom, { x: dims.dx, y: dims.dy })
        gsap.set(hTop, { y: -dims.dy })
        gsap.set(hBottom, { y: dims.dy })
        gsap.set(vLeft, { x: -dims.dx })
        gsap.set(vRight, { x: dims.dx })
        gsap.set(dotTL, { x: -dims.dx, y: -dims.dy })
        gsap.set(dotTR, { x: dims.dx, y: -dims.dy })
        gsap.set(dotBR, { x: dims.dx, y: dims.dy })
        gsap.set(dotBL, { x: -dims.dx, y: dims.dy })
        gsap.set(parenLeft, { x: dims.leftEndX, y: dims.leftEndY })
        gsap.set(parenRight, { x: dims.rightEndX, y: dims.rightEndY })
        gsap.set(pills, { opacity: 1, scale: 1 })
        return
      }

      // 1) Frame intro scale + corner radius: 0.9/24px -> 1.0/0px
      const introTl = gsap.timeline({
        scrollTrigger: {
          trigger: section,
          start: "top bottom",
          end: "top top",
          scrub: scrubVal,
        },
      })
      introTl.fromTo(
        wrapper,
        { "--intro": 0 },
        { "--intro": 1, duration: 1, ease: "none" },
      )

      // 2) Main center choreography: split drafting frame, expand parens, pop 11 pills
      const mainTl = gsap.timeline({
        defaults: { duration: 0.8, ease: "power4.out", force3D: true },
        scrollTrigger: {
          trigger: section,
          start: "top top",
          end: isMobile ? "bottom bottom" : "bottom bottom+=50%",
          scrub: scrubVal,
          invalidateOnRefresh: true,
        },
      })

      mainTl
        .fromTo(lineTop, { x: 0, y: 0 }, { x: -dims.dx, y: -dims.dy }, 0)
        .fromTo(lineBottom, { x: 0, y: 0 }, { x: dims.dx, y: dims.dy }, 0)
        .fromTo(hTop, { y: 0 }, { y: -dims.dy }, 0)
        .fromTo(hBottom, { y: 0 }, { y: dims.dy }, 0)
        .fromTo(vLeft, { x: 0 }, { x: -dims.dx }, 0)
        .fromTo(vRight, { x: 0 }, { x: dims.dx }, 0)
        .fromTo(dotTL, { x: 0, y: 0 }, { x: -dims.dx, y: -dims.dy }, 0)
        .fromTo(dotTR, { x: 0, y: 0 }, { x: dims.dx, y: -dims.dy }, 0)
        .fromTo(dotBR, { x: 0, y: 0 }, { x: dims.dx, y: dims.dy }, 0)
        .fromTo(dotBL, { x: 0, y: 0 }, { x: -dims.dx, y: dims.dy }, 0)
        .fromTo(
          parenLeft,
          { x: 0, y: 0 },
          { x: dims.leftEndX, y: dims.leftEndY },
          0,
        )
        .fromTo(
          parenRight,
          { x: 0, y: 0 },
          { x: dims.rightEndX, y: dims.rightEndY },
          0,
        )
        .fromTo(
          pills,
          { opacity: 0, scale: 0.01 },
          {
            opacity: 1,
            scale: 1,
            duration: 0.4,
            ease: "back.out(1.2)",
            stagger: { each: 0.02, from: "center" },
          },
          0,
        )

      // 3) Frame leave scale + corner radius: 1.0/0px -> 0.9/24px
      const leaveTl = gsap.timeline({
        scrollTrigger: {
          trigger: section,
          start: "bottom bottom",
          end: "+=100%",
          scrub: scrubVal,
        },
      })
      leaveTl.fromTo(
        wrapper,
        { "--leave": 0 },
        { "--leave": 1, duration: 1, ease: "none" },
      )
    }, section)

    const onResize = () => {
      ScrollTrigger.refresh()
    }
    window.addEventListener("resize", onResize, { passive: true })

    return () => {
      window.removeEventListener("resize", onResize)
      ctx.revert()
      setNavInverse(0)
    }
  }, [lang, reducedMotion])

  return (
    <section
      ref={sectionRef}
      aria-label={t("The problem with fragmented agent workflows", "El problema de flujos de agentes fragmentados")}
      className="relative z-[3] -mt-[var(--screen-h)] flex h-[calc(var(--screen-h)*3)] flex-col overflow-clip max-[1023px]:mt-0 max-[479px]:h-[calc(var(--screen-h)*2.3)]"
    >
      <div
        ref={wrapperRef}
        data-scrollbar-dark="true"
        className="sticky top-0 flex h-[100lvh] w-full items-center justify-center overflow-hidden bg-black px-[var(--cont)] text-[#f0f0f0]"
        style={{
          transform:
            "scale(calc(0.9 + 0.1 * var(--intro, 0) - 0.1 * var(--leave, 0))) translateZ(0)",
          borderRadius:
            "clamp(0px, calc(24px * (1 - var(--intro, 0) + var(--leave, 0))), 24px)",
          willChange: "transform",
        }}
      >
        {/* Editorial atmospheric backdrop: CSS radial gradients + blurred ambient Mango Fold silhouettes */}
        <div
          aria-hidden="true"
          className="pointer-events-none absolute inset-0 overflow-hidden"
        >
          <div
            className="absolute inset-0"
            style={{
              background:
                "radial-gradient(60% 55% at 18% 22%, rgba(248, 196, 141, 0.22) 0%, transparent 68%), radial-gradient(50% 50% at 84% 78%, rgba(196, 240, 65, 0.14) 0%, transparent 65%), radial-gradient(55% 45% at 52% 48%, rgba(188, 230, 250, 0.12) 0%, transparent 70%), #000000",
            }}
          />
          <div className="absolute inset-0 opacity-[0.22] blur-[64px]">
            <div className="absolute -left-24 top-[8%] max-[479px]:-left-32">
              <MangoFoldAvatar
                shape="pocket"
                color="#f8c48d"
                eyes="calm"
                size={360}
                seed="bg-pocket"
                animated={inView && !reducedMotion}
                interactive={false}
                trackPointer={false}
              />
            </div>
            <div className="absolute -right-20 bottom-[6%] max-[479px]:-right-32">
              <MangoFoldAvatar
                shape="flower"
                color="#c4f041"
                eyes="sleepy"
                size={320}
                seed="bg-flower"
                animated={inView && !reducedMotion}
                interactive={false}
                trackPointer={false}
              />
            </div>
            <div className="absolute left-1/2 top-1/2 -translate-x-1/2 -translate-y-1/2 max-[479px]:hidden">
              <MangoFoldAvatar
                shape="cloud"
                color="#bce6fa"
                eyes="calm"
                size={300}
                seed="bg-cloud"
                animated={inView && !reducedMotion}
                interactive={false}
                trackPointer={false}
              />
            </div>
          </div>
          {/* Subtle architectural dot matrix + dark editorial vignette */}
          <div
            className="absolute inset-0 opacity-[0.07]"
            style={{
              backgroundImage:
                "radial-gradient(rgba(255,255,255,0.65) 0.75px, transparent 0.75px)",
              backgroundSize: "18px 18px",
            }}
          />
          <div
            className="absolute inset-0"
            style={{
              background:
                "radial-gradient(ellipse at center, transparent 28%, rgba(0, 0, 0, 0.72) 100%)",
            }}
          />
        </div>

        {/* Center drafting crosshair box + headlines + expanding parens + 11 monochrome pills */}
        <div className="relative z-10 flex w-full items-center justify-center">
          <div
            ref={titleWrapRef}
            className="relative flex w-full max-w-[clamp(560px,calc(var(--spacing)*1220),1220px)] flex-col justify-between p-[calc(var(--spacing)*40)] max-[1023px]:max-w-[680px] max-[1023px]:p-6 max-[479px]:max-w-full max-[479px]:p-4"
          >
            <p
              ref={lineTopRef}
              className="loopsii-h2 relative z-10 max-w-[calc(var(--spacing)*620)] self-start text-balance text-[#f0f0f0] max-[479px]:max-w-[260px]"
            >
              {t("Too many terminals,", "Demasiadas terminales,")}
            </p>

            <p
              ref={lineBottomRef}
              className="loopsii-h2 relative z-10 mt-[clamp(220px,calc(var(--spacing)*280),320px)] max-w-[calc(var(--spacing)*640)] self-end text-right text-balance text-[#f0f0f0] max-[1023px]:mt-[240px] max-[479px]:mt-[210px] max-[479px]:max-w-[270px]"
            >
              {t("zero shared context.", "cero contexto compartido.")}
            </p>

            {/* Crosshair architectural lines & 4 corner registration dots */}
            <div aria-hidden="true" className="pointer-events-none absolute inset-0">
              <div
                ref={hTopRef}
                className="absolute -left-1/2 -right-1/2 top-0 h-px bg-white/20"
              />
              <div
                ref={hBottomRef}
                className="absolute bottom-0 -left-1/2 -right-1/2 h-px bg-white/20"
              />
              <div
                ref={vLeftRef}
                className="absolute -bottom-[100vh] -top-[100vh] left-0 w-px bg-white/20"
              />
              <div
                ref={vRightRef}
                className="absolute -bottom-[100vh] -top-[100vh] right-0 w-px bg-white/20"
              />
              <div
                ref={dotTLRef}
                className="absolute left-0 top-0 -ml-1 -mt-1 size-2 bg-[#f0f0f0] max-[479px]:-ml-[3px] max-[479px]:-mt-[3px] max-[479px]:size-1.5"
              />
              <div
                ref={dotTRRef}
                className="absolute right-0 top-0 -mr-1 -mt-1 size-2 bg-[#f0f0f0] max-[479px]:-mr-[3px] max-[479px]:-mt-[3px] max-[479px]:size-1.5"
              />
              <div
                ref={dotBRRef}
                className="absolute bottom-0 right-0 -mb-1 -mr-1 size-2 bg-[#f0f0f0] max-[479px]:-mb-[3px] max-[479px]:-mr-[3px] max-[479px]:size-1.5"
              />
              <div
                ref={dotBLRef}
                className="absolute bottom-0 left-0 -mb-1 -ml-1 size-2 bg-[#f0f0f0] max-[479px]:-mb-[3px] max-[479px]:-ml-[3px] max-[479px]:size-1.5"
              />
            </div>
          </div>

          {/* Center expanding parentheses */}
          <div
            aria-hidden="true"
            className="pointer-events-none absolute left-1/2 top-1/2 z-20 flex -translate-x-1/2 -translate-y-1/2 items-center gap-5 max-[479px]:gap-2"
          >
            <span
              ref={parenLeftRef}
              className="loopsii-h2 inline-block font-light leading-none text-[#f0f0f0] select-none max-[479px]:text-[40px]"
            >
              (
            </span>
            <span
              ref={parenRightRef}
              className="loopsii-h2 inline-block font-light leading-none text-[#f0f0f0] select-none max-[479px]:text-[40px]"
            >
              )
            </span>
          </div>

          {/* 11 monochrome high-contrast pain-point pills */}
          <div
            ref={tagsWrapRef}
            className="pointer-events-none absolute left-1/2 top-1/2 z-30 flex w-full max-w-[clamp(540px,calc(var(--spacing)*860),880px)] -translate-x-1/2 -translate-y-1/2 flex-wrap justify-center gap-2.5 px-4 max-[1023px]:max-w-[620px] max-[479px]:max-w-[330px] max-[479px]:gap-1.5 max-[479px]:px-2"
          >
            {DISTRACTION_PILLS.map((pill, index) => (
              <span
                key={pill.id}
                ref={(el) => {
                  pillRefs.current[index] = el
                }}
                className="inline-flex h-[clamp(44px,calc(var(--spacing)*56),60px)] items-center justify-center whitespace-nowrap rounded-full border border-black bg-[#f0f0f0] px-[clamp(18px,calc(var(--spacing)*28),30px)] text-[clamp(14px,calc(var(--spacing)*21),23px)] font-semibold tracking-[-0.015em] text-black shadow-[0_8px_24px_rgba(0,0,0,0.28)] will-change-transform max-[1023px]:h-[44px] max-[1023px]:px-5 max-[1023px]:text-[15px] max-[479px]:h-[32px] max-[479px]:border-[0.75px] max-[479px]:px-3 max-[479px]:text-[11.5px]"
              >
                {lang === "es" ? pill.es : pill.en}
              </span>
            ))}
          </div>
        </div>
      </div>
    </section>
  )
}
