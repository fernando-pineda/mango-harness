import {
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  type CSSProperties,
  type MouseEvent,
} from "react"
import { MangoFoldAvatar } from "@/components/avatars"
import { LoopsiiButton } from "@/components/ui/LoopsiiButton"
import { WeightHoverLink } from "@/components/ui/WeightHoverLink"
import {
  ALL_RELEASES_URL,
  CONNECTORS_DOCS_URL,
  DAEMON_DOCS_URL,
  DOCS_URL,
  GITHUB_URL,
  RELEASES_URL,
  TESTFLIGHT_URL,
} from "@/data/links"
import { useLang } from "@/i18n/lang"
import { cn } from "@/lib/cn"
import { ensureGsap, ScrollTrigger, usePrefersReducedMotion } from "@/lib/motion"

const HIDE_SCROLL_Y = 320
const COMPACT_SCROLL_Y = 140
const MAX_BAR_WIDTH = 1440
const COMPACT_BAR_WIDTH = 960
const MOUSE_THRESHOLD = { show: 8, hide: 24 } as const
const TOUCH_THRESHOLD = { show: 32, hide: 80 } as const

interface NavItem {
  readonly id: string
  readonly href: string
  readonly labelEn: string
  readonly labelEs: string
}

const NAV_ITEMS: readonly NavItem[] = [
  { id: "bots", href: "#bots", labelEn: "Bots", labelEs: "Bots" },
  {
    id: "features",
    href: "#features",
    labelEn: "Features",
    labelEs: "Funciones",
  },
  {
    id: "download",
    href: "#download",
    labelEn: "Download",
    labelEs: "Descargar",
  },
  { id: "faq", href: "#faq", labelEn: "FAQ", labelEs: "FAQ" },
]

interface MorphDimensions {
  closed: number
  open: number
  openW: number
  barH: number
  shift: number
  legalShift: number
  viewH: number
}

export function SiteNav() {
  const { lang, setLang, t } = useLang()
  const prefersReducedMotion = usePrefersReducedMotion()

  const navRef = useRef<HTMLDivElement | null>(null)
  const slideRef = useRef<HTMLDivElement | null>(null)
  const bodyRef = useRef<HTMLDivElement | null>(null)
  const barRef = useRef<HTMLDivElement | null>(null)
  const barInnerRef = useRef<HTMLDivElement | null>(null)
  const linksRef = useRef<HTMLElement | null>(null)
  const panelRef = useRef<HTMLDivElement | null>(null)
  const outroRef = useRef<HTMLDivElement | null>(null)
  const legalRef = useRef<HTMLDivElement | null>(null)
  const linesXRef = useRef<(HTMLSpanElement | null)[]>([])
  const linesYRef = useRef<(HTMLSpanElement | null)[]>([])
  const dotsRef = useRef<(HTMLSpanElement | null)[]>([])
  const revealRefs = useRef<(HTMLElement | null)[]>([])
  const tileRefs = useRef<(HTMLElement | null)[]>([])

  const [isCompact, setIsCompact] = useState(false)
  const [isOpen, setIsOpen] = useState(false)
  const [isActive, setIsActive] = useState(false)
  const [isMobile, setIsMobile] = useState<boolean>(() => {
    if (typeof window === "undefined") return false
    return window.innerWidth <= 479
  })

  const stateRef = useRef({
    hidden: false,
    near: false,
    forced: false,
    isOpen: false,
    isCompact: false,
    dismissedAtFooter: false,
    travel: 0,
    lastY: 0,
    room: 96,
    compactFit: COMPACT_BAR_WIDTH,
    shown: 1,
    targetShown: 1,
    dims: {
      closed: 0,
      open: 0,
      openW: 0,
      barH: 0,
      shift: 0,
      legalShift: 0,
      viewH: 0,
    } satisfies MorphDimensions,
  })

  const morphTlRef = useRef<gsap.core.Timeline | null>(null)
  const slideTweenRef = useRef<gsap.core.Tween | null>(null)
  const closeRef = useRef<(fromEscape?: boolean) => void>(() => undefined)

  useEffect(() => {
    const mq = window.matchMedia("(max-width: 479px)")
    const sync = () => {
      setIsMobile(mq.matches)
    }
    sync()
    mq.addEventListener("change", sync)
    return () => {
      mq.removeEventListener("change", sync)
    }
  }, [])

  const scrollToTop = useCallback(
    (event: MouseEvent<HTMLAnchorElement>) => {
      event.preventDefault()
      if (stateRef.current.isOpen) {
        closeRef.current(true)
      }
      window.scrollTo({
        top: 0,
        behavior: prefersReducedMotion ? "auto" : "smooth",
      })
    },
    [prefersReducedMotion],
  )

  const handleSectionLink = useCallback(
    (id: string) => (event: MouseEvent<HTMLAnchorElement>) => {
      const target = document.getElementById(id)
      if (!target) return
      event.preventDefault()
      if (stateRef.current.isOpen) {
        closeRef.current(true)
      }
      target.scrollIntoView({
        behavior: prefersReducedMotion ? "auto" : "smooth",
        block: "start",
      })
    },
    [prefersReducedMotion],
  )

  const fitCompactWidth = useCallback(() => {
    const bodyEl = bodyRef.current
    const linksEl = linksRef.current
    const barInnerEl = barInnerRef.current
    if (!bodyEl || !barInnerEl) return

    let fit = 0
    if (linksEl && linksEl.offsetWidth > 0) {
      const cs = getComputedStyle(barInnerEl)
      const firstChild = barInnerEl.firstElementChild as HTMLElement | null
      const lastChild = barInnerEl.lastElementChild as HTMLElement | null
      const leftPad = parseFloat(cs.paddingLeft) || 0
      const rightPad = parseFloat(cs.paddingRight) || 0
      const sideWidth = Math.max(
        leftPad + (firstChild?.offsetWidth ?? 0),
        rightPad + (lastChild?.offsetWidth ?? 0),
      )
      const gap = parseFloat(getComputedStyle(linksEl).columnGap) || 32
      fit = linksEl.offsetWidth + 2 * (sideWidth + gap)
    }

    stateRef.current.compactFit = fit
    bodyEl.style.setProperty("--compact-fit", `${String(Math.ceil(fit))}px`)
  }, [])

  useEffect(() => {
    fitCompactWidth()
  }, [lang, fitCompactWidth])

  useEffect(() => {
    const navEl = navRef.current
    const slideEl = slideRef.current
    const bodyEl = bodyRef.current
    const barEl = barRef.current
    const panelEl = panelRef.current
    const outroEl = outroRef.current
    const legalEl = legalRef.current
    if (
      !navEl ||
      !slideEl ||
      !bodyEl ||
      !barEl ||
      !panelEl ||
      !outroEl ||
      !legalEl
    ) {
      return
    }

    const gsap = ensureGsap()
    const isMouse = window.matchMedia(
      "(hover: hover) and (pointer: fine)",
    ).matches
    const thresholds = isMouse ? MOUSE_THRESHOLD : TOUCH_THRESHOLD
    const st = stateRef.current

    // Guarantee legal tiles start completely hidden with no stale inline styles
    gsap.set(legalEl, { autoAlpha: 0, y: 0, pointerEvents: "none" })

    const syncMetrics = () => {
      const rect = navEl.getBoundingClientRect()
      const barH = Math.max(barEl.scrollHeight, 54)
      st.room = rect.top + barH
      document.documentElement.style.setProperty(
        "--nav-height",
        `${String(Math.ceil(barH))}px`,
      )
      document.documentElement.style.setProperty(
        "--nav-offset",
        `${String(Math.round(rect.top))}px`,
      )
      fitCompactWidth()
    }

    const renderSlide = () => {
      slideEl.style.transform =
        st.shown >= 0.999
          ? ""
          : `translate3d(0, ${((st.shown - 1) * (st.room + 24)).toFixed(2)}px, 0)`
    }

    const setHidden = (nextHidden: boolean) => {
      if (nextHidden === st.hidden) return
      if (nextHidden && st.isOpen) return
      st.hidden = nextHidden
      st.travel = 0
      const target = nextHidden ? 0 : 1
      if (target === st.targetShown) return
      st.targetShown = target
      slideTweenRef.current?.kill()
      if (prefersReducedMotion) {
        st.shown = target
        renderSlide()
      } else {
        slideTweenRef.current = gsap.to(st, {
          shown: target,
          duration: 0.45,
          ease: "power3.out",
          overwrite: true,
          onUpdate: renderSlide,
        })
      }
    }

    const restWidth = () => {
      const maxW = Math.min(navEl.clientWidth, MAX_BAR_WIDTH)
      if (!st.isCompact) return maxW
      const compactTarget =
        window.innerWidth >= 1024 ? COMPACT_BAR_WIDTH : 570
      return Math.min(Math.max(compactTarget, st.compactFit), maxW)
    }

    const measureMorph = () => {
      const prevHeight = bodyEl.style.height
      const prevWidth = bodyEl.style.width
      const prevBarH = barEl.style.height
      const prevPanelMaxH = panelEl.style.maxHeight
      const prevPanelVis = panelEl.style.visibility
      const prevOutroDisplay = outroEl.style.display
      const wasActive = bodyEl.classList.contains("is-active")

      bodyEl.classList.remove("is-active")
      bodyEl.style.height = ""
      barEl.style.height = ""
      panelEl.style.maxHeight = "0px"
      panelEl.style.visibility = "hidden"
      st.dims.closed = Math.max(barEl.offsetHeight, 54)
      st.dims.barH = st.dims.closed

      const viewportW = window.innerWidth
      const targetW = Math.min(
        COMPACT_BAR_WIDTH,
        Math.max(280, viewportW - (viewportW <= 479 ? 32 : 64)),
      )
      st.dims.openW = targetW

      bodyEl.classList.add("is-active")
      bodyEl.style.height = "auto"
      bodyEl.style.width = `${String(targetW)}px`
      barEl.style.height = "0px"
      panelEl.style.maxHeight = "none"
      panelEl.style.visibility = "visible"
      outroEl.style.display = "flex"

      legalEl.style.width = `${String(targetW)}px`
      const legalH = legalEl.offsetHeight || 190
      const maxCardH = Math.max(260, window.innerHeight - legalH - 40)
      const openCardH = Math.min(outroEl.scrollHeight, maxCardH)
      st.dims.open = openCardH

      const navTop = navEl.getBoundingClientRect().top
      const totalH = openCardH + 10 + legalH
      const centeredTop = Math.max(16, (window.innerHeight - totalH) / 2)

      st.dims.viewH = window.innerHeight
      st.dims.shift = centeredTop - navTop
      st.dims.legalShift = centeredTop + openCardH + 10 - navTop

      bodyEl.style.height = prevHeight
      bodyEl.style.width = prevWidth
      barEl.style.height = prevBarH
      panelEl.style.maxHeight = prevPanelMaxH
      panelEl.style.visibility = prevPanelVis
      outroEl.style.display = prevOutroDisplay
      bodyEl.classList.toggle("is-active", wasActive)
    }

    const linesY = linesYRef.current.filter(
      (el): el is HTMLSpanElement => el !== null,
    )
    const linesX = linesXRef.current.filter(
      (el): el is HTMLSpanElement => el !== null,
    )
    const dots = dotsRef.current.filter(
      (el): el is HTMLSpanElement => el !== null,
    )
    const reveals = revealRefs.current.filter(
      (el): el is HTMLElement => el !== null,
    )
    const tiles = tileRefs.current.filter(
      (el): el is HTMLElement => el !== null,
    )

    const openMorph = () => {
      if (st.isOpen || st.dismissedAtFooter) return
      setHidden(false)
      measureMorph()
      st.isOpen = true
      setIsOpen(true)
      setIsActive(true)

      const startH = bodyEl.offsetHeight || st.dims.closed
      const startW = bodyEl.offsetWidth || restWidth()

      bodyEl.classList.add("is-open", "is-active")
      panelEl.style.maxHeight = "none"
      panelEl.style.visibility = "visible"
      panelEl.style.pointerEvents = "auto"
      outroEl.style.display = "flex"
      legalEl.style.width = `${String(st.dims.openW)}px`
      legalEl.style.pointerEvents = "auto"

      morphTlRef.current?.kill()

      if (prefersReducedMotion) {
        gsap.set(bodyEl, {
          height: st.dims.open,
          width: st.dims.openW,
          y: st.dims.shift,
        })
        gsap.set(barEl, { height: 0, autoAlpha: 0 })
        gsap.set(reveals, { autoAlpha: 1, yPercent: 0 })
        gsap.set(linesY, { scaleY: 1, autoAlpha: 1 })
        gsap.set(linesX, { scaleX: 1, autoAlpha: 1 })
        gsap.set(dots, { scale: 1, autoAlpha: 1 })
        gsap.set(legalEl, {
          autoAlpha: 1,
          y: st.dims.legalShift,
          pointerEvents: "auto",
        })
        gsap.set(tiles, { y: 0 })
        return
      }

      gsap.set(bodyEl, { height: startH, width: startW })
      gsap.set(reveals, { autoAlpha: 0, yPercent: 24 })
      gsap.set(legalEl, {
        autoAlpha: 0,
        y: st.dims.legalShift,
        pointerEvents: "auto",
      })
      gsap.set(tiles, { y: 28 })
      gsap.set(linesY, { scaleY: 0, autoAlpha: 0 })
      gsap.set(linesX, { scaleX: 0, autoAlpha: 0 })
      gsap.set(dots, { scale: 0, autoAlpha: 0 })

      const tl = gsap.timeline()
      morphTlRef.current = tl

      tl.to(barEl, { autoAlpha: 0, duration: 0.2, ease: "power2.out" }, 0)
        .to(
          bodyEl,
          {
            height: st.dims.open,
            width: st.dims.openW,
            y: st.dims.shift,
            duration: 0.85,
            ease: "power3.inOut",
          },
          0.05,
        )
        .to(barEl, { height: 0, duration: 0.85, ease: "power3.inOut" }, 0.05)
        .to(
          reveals,
          {
            autoAlpha: 1,
            yPercent: 0,
            duration: 0.65,
            ease: "expo.out",
            stagger: 0.045,
          },
          0.4,
        )
        .to(
          linesY,
          { scaleY: 1, autoAlpha: 1, duration: 0.72, ease: "power3.inOut" },
          0.05,
        )
        .to(
          linesX,
          {
            scaleX: 1,
            autoAlpha: 1,
            duration: 0.56,
            ease: "power3.inOut",
            stagger: 0.14,
          },
          0.16,
        )
        .to(
          dots,
          {
            scale: 1,
            autoAlpha: 1,
            duration: 0.36,
            ease: "back.out(3)",
            stagger: (idx: number) => Math.floor(idx / 2) * 0.12,
          },
          0.54,
        )
        .to(
          legalEl,
          {
            autoAlpha: 1,
            y: st.dims.legalShift,
            duration: 0.55,
            ease: "expo.out",
          },
          0.7,
        )
        .to(
          tiles,
          { y: 0, duration: 0.72, ease: "expo.out", stagger: 0.06 },
          0.7,
        )
    }

    const closeMorph = (fromEscape = false) => {
      if (fromEscape) {
        st.dismissedAtFooter = true
      }

      // Immediately hide legal tiles so they never linger or leak when scrolling back up
      gsap.killTweensOf(legalEl)
      gsap.set(legalEl, { autoAlpha: 0, y: 0, pointerEvents: "none" })

      if (!st.isOpen) return
      st.isOpen = false
      setIsOpen(false)
      bodyEl.classList.remove("is-open")

      morphTlRef.current?.kill()

      const finishClose = () => {
        setIsActive(false)
        bodyEl.classList.remove("is-active")
        panelEl.style.maxHeight = "0px"
        panelEl.style.visibility = "hidden"
        panelEl.style.pointerEvents = "none"
        outroEl.style.display = "none"
        gsap.set(bodyEl, { clearProps: "height,width,y" })
        gsap.set(barEl, { clearProps: "height,opacity,visibility" })
        gsap.set(legalEl, { autoAlpha: 0, y: 0, pointerEvents: "none" })
        gsap.set(tiles, { clearProps: "y" })
        gsap.set([...linesX, ...linesY, ...dots], { clearProps: "all" })
        gsap.set(reveals, { clearProps: "opacity,visibility,transform" })
      }

      if (prefersReducedMotion) {
        finishClose()
        return
      }

      const tl = gsap.timeline({ onComplete: finishClose })
      morphTlRef.current = tl

      tl.to(
        [...linesX, ...linesY, ...dots],
        { autoAlpha: 0, duration: 0.16, ease: "power2.in" },
        0,
      )
        .to(
          reveals,
          {
            autoAlpha: 0,
            yPercent: 10,
            duration: 0.2,
            ease: "power2.in",
            stagger: { each: 0.015, from: "end" },
          },
          0,
        )
        .to(
          bodyEl,
          {
            height: st.dims.closed,
            width: restWidth(),
            y: 0,
            duration: 0.56,
            ease: "power3.inOut",
          },
          0.06,
        )
        .to(
          barEl,
          { height: st.dims.barH, duration: 0.56, ease: "power3.inOut" },
          0.06,
        )
        .to(barEl, { autoAlpha: 1, duration: 0.22, ease: "power2.out" }, 0.4)
    }

    closeRef.current = closeMorph

    syncMetrics()
    st.lastY = window.scrollY
    const initialCompact = window.scrollY > COMPACT_SCROLL_Y
    st.isCompact = initialCompact
    setIsCompact(initialCompact)

    const onScroll = () => {
      const y = Math.max(0, window.scrollY)
      const delta = y - st.lastY
      st.lastY = y

      const nextCompact = y > COMPACT_SCROLL_Y
      if (nextCompact !== st.isCompact) {
        st.isCompact = nextCompact
        fitCompactWidth()
        setIsCompact(nextCompact)
      }

      if (Math.abs(delta) > window.innerHeight) {
        st.travel = 0
      } else if (delta * st.travel < 0) {
        st.travel = delta
      } else {
        st.travel += delta
      }

      const isFree =
        !st.near &&
        !st.forced &&
        !st.isOpen &&
        !navEl.querySelector(":focus-visible")

      if (st.hidden && (y < HIDE_SCROLL_Y || st.travel <= -thresholds.show)) {
        setHidden(false)
      } else if (
        !st.hidden &&
        y >= HIDE_SCROLL_Y &&
        st.travel >= thresholds.hide &&
        isFree
      ) {
        setHidden(true)
      }
    }

    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape" && st.isOpen) {
        closeMorph(true)
      }
    }

    const onFocusIn = (event: FocusEvent) => {
      const target = event.target
      if (target instanceof HTMLElement && target.matches(":focus-visible")) {
        setHidden(false)
      }
    }

    const onPointerMove = (event: PointerEvent) => {
      st.near = event.clientY < st.room + 18
      if (st.near) setHidden(false)
    }

    const onPointerLeave = () => {
      st.near = false
    }

    let resizeFrame = 0
    const onResize = () => {
      cancelAnimationFrame(resizeFrame)
      resizeFrame = requestAnimationFrame(() => {
        syncMetrics()
        if (st.isOpen) {
          measureMorph()
          gsap.set(bodyEl, {
            height: st.dims.open,
            width: st.dims.openW,
            y: st.dims.shift,
          })
          gsap.set(legalEl, { width: st.dims.openW, y: st.dims.legalShift })
        }
      })
    }

    const staySection = document.querySelector("[data-nav-stay]")
    const stayTrigger = staySection
      ? ScrollTrigger.create({
          trigger: staySection,
          start: "top center",
          onEnter: () => {
            st.forced = true
            setHidden(false)
          },
          onLeaveBack: () => {
            st.forced = false
          },
        })
      : null

    const footerSection = document.querySelector("[data-footer-trigger]")
    const footerTrigger = footerSection
      ? ScrollTrigger.create({
          trigger: footerSection,
          start: "top 82%",
          onEnter: () => {
            st.dismissedAtFooter = false
            openMorph()
          },
          onLeaveBack: () => {
            st.dismissedAtFooter = false
            closeMorph(false)
          },
        })
      : null

    window.addEventListener("scroll", onScroll, { passive: true })
    window.addEventListener("resize", onResize, { passive: true })
    document.addEventListener("keydown", onKeyDown)
    navEl.addEventListener("focusin", onFocusIn)
    if (isMouse) {
      document.addEventListener("pointermove", onPointerMove, { passive: true })
      document.documentElement.addEventListener("pointerleave", onPointerLeave)
    }

    return () => {
      cancelAnimationFrame(resizeFrame)
      morphTlRef.current?.kill()
      slideTweenRef.current?.kill()
      stayTrigger?.kill()
      footerTrigger?.kill()
      gsap.set(legalEl, { autoAlpha: 0, y: 0, pointerEvents: "none" })
      window.removeEventListener("scroll", onScroll)
      window.removeEventListener("resize", onResize)
      document.removeEventListener("keydown", onKeyDown)
      navEl.removeEventListener("focusin", onFocusIn)
      if (isMouse) {
        document.removeEventListener("pointermove", onPointerMove)
        document.documentElement.removeEventListener(
          "pointerleave",
          onPointerLeave,
        )
      }
    }
  }, [fitCompactWidth, prefersReducedMotion])

  const navCopy = useMemo(
    () => ({
      download: t("Download", "Descargar"),
      heading: t("Run your bots locally", "Ejecuta tus bots en local"),
      note: t(
        "One local daemon · macOS, Linux & iPhone",
        "Un daemon local · macOS, Linux y iPhone",
      ),
      ctaRelease: t("Download Latest Release", "Descargar última versión"),
      ctaTestFlight: t("Join iPhone TestFlight", "Unirse a TestFlight (iPhone)"),
      closeFooter: t("Close footer overlay", "Cerrar menú del pie"),
      product: t("Product", "Producto"),
      downloads: t("Downloads & Docs", "Descargas y docs"),
      project: t("Project & Links", "Proyecto y enlaces"),
      latestRelease: t("Latest Release", "Última versión"),
      allReleases: t("All Releases", "Todas las versiones"),
      testFlight: t("iPhone TestFlight", "TestFlight iPhone"),
      architecture: t("Architecture", "Arquitectura"),
      daemonDocs: t("Daemon Setup", "Docs del daemon"),
      connectorsDocs: t("Connectors", "Conectores"),
    }),
    [t],
  )

  return (
    <div
      ref={navRef}
      data-site-nav
      className="pointer-events-none fixed inset-x-4 top-3 z-30 flex justify-center sm:inset-x-6 sm:top-4 lg:inset-x-10 lg:top-5 max-[479px]:inset-x-2.5"
    >
      <div
        ref={slideRef}
        className="flex w-full justify-center will-change-transform"
      >
        <div
          ref={bodyRef}
          className={cn(
            "mh-nav-body pointer-events-auto relative flex flex-col overflow-hidden",
            isCompact && !isActive && "is-compact",
          )}
          style={{
            width: isActive
              ? undefined
              : isCompact
                ? `min(max(${String(COMPACT_BAR_WIDTH)}px, var(--compact-fit, 0px)), 100%)`
                : `min(${String(MAX_BAR_WIDTH)}px, 100%)`,
          }}
        >
          {/* Floating monochrome top bar */}
          <div
            ref={barRef}
            className="relative w-full shrink-0 overflow-hidden"
          >
            <div
              ref={barInnerRef}
              className="relative flex h-[54px] w-full items-center justify-between gap-3 px-4 sm:h-[62px] sm:px-7 max-[479px]:gap-2 max-[479px]:px-3"
            >
              {/* Brand: floating Fold avatar (zero card/border/bg) + generous gap */}
              <a
                href="#top"
                onClick={scrollToTop}
                className="relative z-10 inline-flex shrink-0 items-center gap-3 whitespace-nowrap font-sans text-[15px] font-semibold tracking-[-0.025em] text-[var(--nav-ink,#1c1c1e)] no-underline focus-visible:outline-2 focus-visible:outline-offset-4 focus-visible:outline-current max-[479px]:gap-2 max-[479px]:text-[13.5px]"
              >
                <span className="inline-flex h-8 w-8 shrink-0 items-center justify-center max-[479px]:h-7 max-[479px]:w-7">
                  <MangoFoldAvatar
                    shape="slender"
                    eyes="happy"
                    color="#f8c48d"
                    size={isMobile ? 24 : 28}
                    animated
                  />
                </span>
                <span>Mango Harness</span>
              </a>

              {/* Center desktop navigation links */}
              <nav
                ref={linksRef}
                aria-label={t("Primary navigation", "Navegación principal")}
                className="absolute left-1/2 top-1/2 z-10 hidden -translate-x-1/2 -translate-y-1/2 items-center gap-8 lg:flex"
              >
                {NAV_ITEMS.map((item) => (
                  <WeightHoverLink
                    key={item.id}
                    href={item.href}
                    onClick={handleSectionLink(item.id)}
                    baseWeight={500}
                    maxWeight={760}
                    className="text-[14.5px] leading-none tracking-[-0.015em] text-[var(--nav-ink,#1c1c1e)]"
                  >
                    {lang === "es" ? item.labelEs : item.labelEn}
                  </WeightHoverLink>
                ))}
              </nav>

              {/* Right controls: crisp EN/ES segmented pill + single monochrome CTA */}
              <div className="relative z-10 flex shrink-0 items-center gap-3.5 max-[479px]:gap-2">
                <div
                  role="group"
                  aria-label={t("Language", "Idioma")}
                  className="inline-flex h-9 shrink-0 items-center rounded-full border p-1 font-sans max-[479px]:h-8 max-[479px]:p-0.5"
                  style={
                    {
                      "--lang-muted":
                        "color-mix(in srgb, #d4d4d4 calc(var(--nav-inverse, 0) * 100%), #6e6e73)",
                      backgroundColor:
                        "color-mix(in srgb, #3a3a3c calc(var(--nav-inverse, 0) * 100%), #f5f5f3)",
                      borderColor:
                        "color-mix(in srgb, rgba(255,255,255,0.16) calc(var(--nav-inverse, 0) * 100%), #e5e5e5)",
                    } as CSSProperties
                  }
                >
                  {(["en", "es"] as const).map((code) => {
                    const active = lang === code
                    return (
                      <button
                        key={code}
                        type="button"
                        onClick={() => {
                          setLang(code)
                        }}
                        aria-pressed={active}
                        aria-label={code === "en" ? "English" : "Español"}
                        className={cn(
                          "inline-flex cursor-pointer items-center justify-center rounded-full border-0 px-2.5 py-1 text-[12px] font-medium leading-none transition-colors duration-200 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-current max-[479px]:px-2 max-[479px]:text-[11px]",
                          active
                            ? "bg-[var(--nav-ink,#1c1c1e)] text-[var(--nav-label,#ffffff)]"
                            : "bg-transparent text-[var(--lang-muted)] hover:text-[var(--nav-ink,#1c1c1e)]",
                        )}
                      >
                        {code.toUpperCase()}
                      </button>
                    )
                  })}
                </div>

                <LoopsiiButton
                  href={RELEASES_URL}
                  external
                  variant="inverse"
                  size="sm"
                  ariaLabel={navCopy.download}
                  className="max-[479px]:h-8 max-[479px]:gap-1.5 max-[479px]:px-3 max-[479px]:text-[12px]"
                >
                  {navCopy.download}
                </LoopsiiButton>
              </div>
            </div>
          </div>

          {/* Morphed footer overlay card */}
          <div
            ref={panelRef}
            aria-hidden={!isOpen}
            inert={!isOpen}
            className="w-full overflow-hidden"
            style={{
              maxHeight: 0,
              visibility: "hidden",
              pointerEvents: "none",
            }}
          >
            <div
              ref={outroRef}
              className="relative flex min-h-[min(calc(100svh-310px),440px)] w-full flex-col items-center justify-center rounded-[24px] bg-white px-7 py-12 text-center text-[#1c1c1e] sm:px-16 sm:py-16 max-[479px]:min-h-[320px] max-[479px]:px-6 max-[479px]:py-12"
              style={{ display: "none" }}
            >
              {/* 4 architectural monochrome hairline crosshairs + registration dots */}
              <div
                aria-hidden="true"
                className="pointer-events-none absolute inset-0"
              >
                <span
                  ref={(el) => {
                    linesYRef.current[0] = el
                  }}
                  className="absolute inset-y-0 left-[40px] w-px origin-top bg-[#1c1c1e]/15 max-[479px]:left-[24px]"
                />
                <span
                  ref={(el) => {
                    linesYRef.current[1] = el
                  }}
                  className="absolute inset-y-0 right-[40px] w-px origin-top bg-[#1c1c1e]/15 max-[479px]:right-[24px]"
                />
                <span
                  ref={(el) => {
                    linesXRef.current[0] = el
                  }}
                  className="absolute inset-x-0 top-[40px] h-px origin-left bg-[#1c1c1e]/15 max-[479px]:top-[24px]"
                />
                <span
                  ref={(el) => {
                    linesXRef.current[1] = el
                  }}
                  className="absolute inset-x-0 bottom-[40px] h-px origin-left bg-[#1c1c1e]/15 max-[479px]:bottom-[24px]"
                />
                <span
                  ref={(el) => {
                    dotsRef.current[0] = el
                  }}
                  className="absolute left-[36px] top-[36px] h-[8px] w-[8px] bg-[#1c1c1e] max-[479px]:left-[21px] max-[479px]:top-[21px] max-[479px]:h-[6px] max-[479px]:w-[6px]"
                />
                <span
                  ref={(el) => {
                    dotsRef.current[1] = el
                  }}
                  className="absolute right-[36px] top-[36px] h-[8px] w-[8px] bg-[#1c1c1e] max-[479px]:right-[21px] max-[479px]:top-[21px] max-[479px]:h-[6px] max-[479px]:w-[6px]"
                />
                <span
                  ref={(el) => {
                    dotsRef.current[2] = el
                  }}
                  className="absolute bottom-[36px] left-[36px] h-[8px] w-[8px] bg-[#1c1c1e] max-[479px]:bottom-[21px] max-[479px]:left-[21px] max-[479px]:h-[6px] max-[479px]:w-[6px]"
                />
                <span
                  ref={(el) => {
                    dotsRef.current[3] = el
                  }}
                  className="absolute bottom-[36px] right-[36px] h-[8px] w-[8px] bg-[#1c1c1e] max-[479px]:bottom-[21px] max-[479px]:right-[21px] max-[479px]:h-[6px] max-[479px]:w-[6px]"
                />
              </div>

              {/* Minimal monochrome close/escape control */}
              <button
                type="button"
                onClick={() => {
                  closeRef.current(true)
                }}
                aria-label={navCopy.closeFooter}
                className="absolute right-[54px] top-[52px] z-20 inline-flex h-8 w-8 cursor-pointer items-center justify-center rounded-full border border-[#e5e5e5] bg-white text-[15px] leading-none text-[#6e6e73] transition-colors hover:border-[#1c1c1e] hover:bg-[#1c1c1e] hover:text-white focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-[#1c1c1e] max-[479px]:right-[34px] max-[479px]:top-[34px]"
              >
                <span aria-hidden="true">×</span>
              </button>

              <p
                ref={(el) => {
                  revealRefs.current[0] = el
                }}
                data-overlay-reveal
                className="relative z-10 max-w-[14ch] font-sans text-[clamp(30px,calc(var(--u-head)*68),72px)] font-medium leading-[1.02] tracking-[-0.032em] text-[#1c1c1e]"
              >
                {navCopy.heading}
              </p>

              <p
                ref={(el) => {
                  revealRefs.current[1] = el
                }}
                data-overlay-reveal
                className="relative z-10 mt-4 max-w-[36ch] font-sans text-[clamp(15px,calc(var(--u)*20),21px)] font-medium leading-[1.4] tracking-[-0.015em] text-[#6e6e73]"
              >
                {navCopy.note}
              </p>

              <div
                ref={(el) => {
                  revealRefs.current[2] = el
                }}
                data-overlay-reveal
                className="relative z-10 mt-9 flex flex-wrap items-center justify-center gap-3 max-[479px]:mt-7"
              >
                <LoopsiiButton
                  href={RELEASES_URL}
                  external
                  variant="default"
                  size="md"
                >
                  {navCopy.ctaRelease}
                </LoopsiiButton>
                <LoopsiiButton
                  href={TESTFLIGHT_URL}
                  external
                  variant="secondary"
                  size="md"
                >
                  {navCopy.ctaTestFlight}
                </LoopsiiButton>
              </div>
            </div>
          </div>
        </div>
      </div>

      {/* 3 white monochrome footer tiles below the morphed overlay card */}
      <div
        ref={legalRef}
        aria-hidden={!isOpen}
        inert={!isOpen}
        className={cn(
          "nav_legal absolute left-1/2 top-0 grid w-[960px] max-w-[calc(100vw-32px)] -translate-x-1/2 grid-cols-3 gap-2 font-sans text-[14.5px] leading-[1.45] text-[#1c1c1e] max-[639px]:grid-cols-2",
          isOpen
            ? "pointer-events-auto"
            : "pointer-events-none invisible opacity-0",
        )}
      >
        <nav
          ref={(el) => {
            tileRefs.current[0] = el
          }}
          aria-label={navCopy.product}
          className="flex flex-col items-start gap-1.5 whitespace-nowrap rounded-[20px] border border-[#e5e5e5] bg-white px-7 py-6 max-[1023px]:px-6 max-[1023px]:py-5 max-[479px]:p-4"
        >
          <p className="mb-1 text-[11px] font-semibold uppercase tracking-[0.08em] text-[#8e8e93]">
            {navCopy.product}
          </p>
          {NAV_ITEMS.map((item) => (
            <WeightHoverLink
              key={`footer-${item.id}`}
              href={item.href}
              onClick={handleSectionLink(item.id)}
              baseWeight={400}
              maxWeight={700}
              className="text-[#1c1c1e]"
            >
              {lang === "es" ? item.labelEs : item.labelEn}
            </WeightHoverLink>
          ))}
        </nav>

        <nav
          ref={(el) => {
            tileRefs.current[1] = el
          }}
          aria-label={navCopy.downloads}
          className="flex flex-col items-start gap-1.5 whitespace-nowrap rounded-[20px] border border-[#e5e5e5] bg-white px-7 py-6 max-[1023px]:px-6 max-[1023px]:py-5 max-[479px]:p-4"
        >
          <p className="mb-1 text-[11px] font-semibold uppercase tracking-[0.08em] text-[#8e8e93]">
            {navCopy.downloads}
          </p>
          <WeightHoverLink
            href={RELEASES_URL}
            external
            baseWeight={400}
            maxWeight={700}
            className="text-[#1c1c1e]"
          >
            {navCopy.latestRelease}
          </WeightHoverLink>
          <WeightHoverLink
            href={ALL_RELEASES_URL}
            external
            baseWeight={400}
            maxWeight={700}
            className="text-[#1c1c1e]"
          >
            {navCopy.allReleases}
          </WeightHoverLink>
          <WeightHoverLink
            href={TESTFLIGHT_URL}
            external
            baseWeight={400}
            maxWeight={700}
            className="text-[#1c1c1e]"
          >
            {navCopy.testFlight}
          </WeightHoverLink>
          <WeightHoverLink
            href={DOCS_URL}
            external
            baseWeight={400}
            maxWeight={700}
            className="text-[#1c1c1e]"
          >
            {navCopy.architecture}
          </WeightHoverLink>
        </nav>

        <nav
          ref={(el) => {
            tileRefs.current[2] = el
          }}
          aria-label={navCopy.project}
          className="flex flex-col items-start gap-1.5 whitespace-nowrap rounded-[20px] border border-[#e5e5e5] bg-white px-7 py-6 max-[1023px]:px-6 max-[1023px]:py-5 max-[639px]:col-span-2 max-[639px]:flex-row max-[639px]:flex-wrap max-[639px]:items-center max-[639px]:justify-between max-[639px]:gap-y-2 max-[479px]:p-4"
        >
          <p className="mb-1 w-full text-[11px] font-semibold uppercase tracking-[0.08em] text-[#8e8e93]">
            {navCopy.project}
          </p>
          <WeightHoverLink
            href={GITHUB_URL}
            external
            baseWeight={400}
            maxWeight={700}
            className="text-[#1c1c1e]"
          >
            GitHub
          </WeightHoverLink>
          <WeightHoverLink
            href={DAEMON_DOCS_URL}
            external
            baseWeight={400}
            maxWeight={700}
            className="text-[#1c1c1e]"
          >
            {navCopy.daemonDocs}
          </WeightHoverLink>
          <WeightHoverLink
            href={CONNECTORS_DOCS_URL}
            external
            baseWeight={400}
            maxWeight={700}
            className="text-[#1c1c1e]"
          >
            {navCopy.connectorsDocs}
          </WeightHoverLink>
          <p className="mt-1 text-[13px] text-[#6e6e73] max-[639px]:w-full">
            © Mango Harness 2026
          </p>
        </nav>
      </div>
    </div>
  )
}
