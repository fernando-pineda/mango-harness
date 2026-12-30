import { useEffect } from "react"
import { MotionConfig } from "motion/react"
import { AppDemoSection } from "@/components/sections/AppDemoSection"
import { DistractionSection } from "@/components/sections/DistractionSection"
import { FaqSection } from "@/components/sections/FaqSection"
import { FeaturesSection } from "@/components/sections/FeaturesSection"
import { FoldersSection } from "@/components/sections/FoldersSection"
import { HeroSection } from "@/components/sections/HeroSection"
import { HighlightsSection } from "@/components/sections/HighlightsSection"
import { IntroOrbitSection } from "@/components/sections/IntroOrbitSection"
import { OutroFooterSection } from "@/components/sections/OutroFooterSection"
import { PricingSection } from "@/components/sections/PricingSection"
import { RoadmapSection } from "@/components/sections/RoadmapSection"
import { SiteNav } from "@/components/sections/SiteNav"
import { StackSection } from "@/components/sections/StackSection"
import { TestimonialsSection } from "@/components/sections/TestimonialsSection"
import { WaitlistSection } from "@/components/sections/WaitlistSection"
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
    <div className="relative min-h-screen text-black">
      <SiteNav />
      <main className="relative z-2">
        <div className="bg-[#f0f0f0]">
          <HeroSection />
          <IntroOrbitSection />
          <DistractionSection />
          <AppDemoSection />
          <StackSection />
          <HighlightsSection />
          <FoldersSection />
          <FeaturesSection />
          <TestimonialsSection />
          <div className="loopsii-grid-band">
            <PricingSection />
            <RoadmapSection />
            <WaitlistSection />
          </div>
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
