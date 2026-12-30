import { useEffect } from "react"
import { MotionConfig } from "motion/react"
import { AppDemoSection } from "@/components/sections/AppDemoSection"
import { DownloadSection } from "@/components/sections/DownloadSection"
import { FaqSection } from "@/components/sections/FaqSection"
import { FeaturesSection } from "@/components/sections/FeaturesSection"
import { FoldersSection } from "@/components/sections/FoldersSection"
import { HeroSection } from "@/components/sections/HeroSection"
import { HighlightsSection } from "@/components/sections/HighlightsSection"
import { IntroOrbitSection } from "@/components/sections/IntroOrbitSection"
import { OutroFooterSection } from "@/components/sections/OutroFooterSection"
import { SiteNav } from "@/components/sections/SiteNav"
import { LangProvider } from "@/i18n/lang"
import { ensureGsap, ScrollTrigger } from "@/lib/motion"

function LandingShell() {
  useEffect(() => {
    ensureGsap()
    let cancelled = false
    void document.fonts.ready.then(() => {
      if (!cancelled) {
        ScrollTrigger.refresh()
      }
    })
    const onLoad = () => {
      ScrollTrigger.refresh()
    }
    window.addEventListener("load", onLoad)
    return () => {
      cancelled = true
      window.removeEventListener("load", onLoad)
    }
  }, [])

  return (
    <div className="relative min-h-screen bg-[#ffffff] text-[#1c1c1e]">
      <SiteNav />
      <main className="relative z-2">
        <div className="bg-[#ffffff]">
          <HeroSection />
          <IntroOrbitSection />
          <AppDemoSection />
          <HighlightsSection />
          <FoldersSection />
          <FeaturesSection />
          <DownloadSection />
          <FaqSection />
        </div>
        <OutroFooterSection />
      </main>
    </div>
  )
}

export function App() {
  return (
    <MotionConfig reducedMotion="user">
      <LangProvider>
        <LandingShell />
      </LangProvider>
    </MotionConfig>
  )
}
