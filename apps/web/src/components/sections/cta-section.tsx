import { motion } from "motion/react"
import { Terminal } from "@/components/animate-ui/icons/terminal"
import { AppleIcon, DownloadIcon, GitHubMark, SmartphoneIcon } from "@/components/icons/brand-icons"
import { PillLink } from "@/components/ui/pill-button"
import { DOCS_URL, GITHUB_URL, RELEASES_URL, TESTFLIGHT_URL } from "@/data/homepage"

const DOWNLOAD_TARGETS = [
  {
    id: "macos",
    title: "macOS Apple Silicon",
    badge: "DMG · Local daemon included",
    description:
      "Signed and notarized Mango Harness.app with the local mango-harnessd daemon, mh CLI, and MCPJungle bundled inside. Drag to Applications and start immediately.",
    cta: "Download macOS DMG",
    href: RELEASES_URL,
    icon: <AppleIcon className="size-4" />,
    primary: true,
  },
  {
    id: "linux",
    title: "Linux x86_64",
    badge: "Daemon · Desktop · voxl",
    description:
      "Native Rune desktop client, thin mango-harnessd daemon with systemd user service, mh CLI, MCPJungle gateway, and bundled voxl live browser streaming.",
    cta: "Download Linux release",
    href: RELEASES_URL,
    icon: <Terminal size={15} />,
    primary: false,
  },
  {
    id: "ios",
    title: "iPhone Companion",
    badge: "SwiftUI · Tailscale pairing",
    description:
      "Native iPhone app synced with your daemon over Tailscale. Pair in seconds using a one-time QR code from Settings with push notifications when agents need you.",
    cta: "Join public TestFlight",
    href: TESTFLIGHT_URL,
    icon: <SmartphoneIcon className="size-4" />,
    primary: false,
  },
] as const

export function CtaSection() {
  return (
    <section
      id="download"
      aria-labelledby="download-heading"
      className="mx-auto mb-24 w-full max-w-7xl scroll-mt-20 px-5 sm:mb-40 sm:px-8"
    >
      <motion.div
        initial={{ opacity: 0, y: 18 }}
        whileInView={{ opacity: 1, y: 0 }}
        viewport={{ once: true, amount: 0.25 }}
        transition={{ duration: 0.5 }}
        className="flex flex-col items-center text-center"
      >
        <p className="font-mono text-xs tracking-[0.18em] text-muted-foreground uppercase">
          Self-hosted · Local-first
        </p>
        <h2
          id="download-heading"
          className="font-display mt-3 text-4xl font-[450] tracking-tight text-balance sm:text-5xl"
        >
          Download Mango Harness
        </h2>
        <p className="mt-4 max-w-xl text-base leading-relaxed text-muted-foreground text-pretty">
          Run locally on your Mac with the bundled daemon, host on a Linux machine or VPS, and pair your iPhone over Tailscale.
        </p>

        <div className="mt-12 grid w-full gap-5 text-left md:grid-cols-3">
          {DOWNLOAD_TARGETS.map((target) => (
            <div
              key={target.id}
              className="flex flex-col justify-between rounded-2xl bg-card p-6 shadow-(--custom-shadow) ring-1 ring-border/60"
            >
              <div>
                <div className="flex items-center justify-between gap-2">
                  <span className="inline-flex size-9 items-center justify-center rounded-xl bg-muted text-foreground">
                    {target.icon}
                  </span>
                  <span className="font-mono text-[11px] text-muted-foreground">
                    {target.badge}
                  </span>
                </div>
                <h3 className="font-display mt-5 text-xl font-medium tracking-tight text-foreground">
                  {target.title}
                </h3>
                <p className="mt-2 text-sm leading-relaxed text-muted-foreground text-pretty">
                  {target.description}
                </p>
              </div>

              <div className="mt-6">
                <PillLink
                  href={target.href}
                  variant={target.primary ? "primary" : "secondary"}
                  size="md"
                  external
                  className="w-full"
                >
                  <DownloadIcon className="size-3.5" />
                  <span>{target.cta}</span>
                </PillLink>
              </div>
            </div>
          ))}
        </div>

        <div className="mt-10 flex flex-wrap items-center justify-center gap-3">
          <PillLink href={GITHUB_URL} variant="secondary" size="md" external className="px-5">
            <GitHubMark className="size-4" />
            <span>View on GitHub</span>
          </PillLink>
          <PillLink href={DOCS_URL} variant="ghost" size="md" external>
            <span>Read architecture docs</span>
          </PillLink>
        </div>
      </motion.div>
    </section>
  )
}
