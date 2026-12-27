import type { ReactNode } from "react"
import { motion } from "motion/react"
import { LaptopIcon, MangoMark, MoonIcon, SunIcon } from "@/components/icons/brand-icons"
import {
  ALL_RELEASES_URL,
  CONNECTORS_DOCS_URL,
  DAEMON_DOCS_URL,
  DOCS_URL,
  GITHUB_URL,
  RELEASES_URL,
  TESTFLIGHT_URL,
} from "@/data/homepage"
import type { ThemeMode } from "@/hooks/use-theme"
import { cn } from "@/lib/cn"

interface FooterLink {
  readonly label: string
  readonly href: string
  readonly external?: boolean
}

const PRODUCT_LINKS: readonly FooterLink[] = [
  { label: "Chief & Agents", href: "#chief" },
  { label: "Bots & Groups", href: "#bots" },
  { label: "Journeys & Browser", href: "#journeys" },
  { label: "Watchers & Connectors", href: "#watchers" },
  { label: "Memories & Wiki", href: "#learning" },
  { label: "iPhone Companion", href: "#companion" },
  { label: "FAQ", href: "#faq" },
]

const RESOURCE_LINKS: readonly FooterLink[] = [
  { label: "Architecture", href: DOCS_URL, external: true },
  { label: "Daemon & Pairing", href: DAEMON_DOCS_URL, external: true },
  { label: "MCPJungle Connectors", href: CONNECTORS_DOCS_URL, external: true },
  { label: "Releases", href: ALL_RELEASES_URL, external: true },
  { label: "GitHub", href: GITHUB_URL, external: true },
]

const DOWNLOAD_LINKS: readonly FooterLink[] = [
  { label: "macOS Apple Silicon DMG", href: RELEASES_URL, external: true },
  { label: "Linux x86_64 Release", href: RELEASES_URL, external: true },
  { label: "iPhone TestFlight", href: TESTFLIGHT_URL, external: true },
]

const PROJECT_LINKS: readonly FooterLink[] = [
  { label: "Source Code", href: GITHUB_URL, external: true },
  { label: "Latest Release", href: RELEASES_URL, external: true },
]

const THEME_OPTIONS: readonly {
  readonly mode: ThemeMode
  readonly label: string
  readonly icon: ReactNode
}[] = [
  { mode: "system", label: "System", icon: <LaptopIcon className="relative z-10 size-3.5" /> },
  { mode: "light", label: "Light", icon: <SunIcon className="relative z-10 size-3.5" /> },
  { mode: "dark", label: "Dark", icon: <MoonIcon className="relative z-10 size-3.5" /> },
]

interface SiteFooterProps {
  readonly theme: ThemeMode
  readonly onThemeChange: (theme: ThemeMode) => void
}

function FooterLinkList({
  title,
  links,
}: {
  readonly title: string
  readonly links: readonly FooterLink[]
}) {
  return (
    <div className="flex flex-col gap-3">
      <h3 className="text-sm font-[450] text-foreground">{title}</h3>
      <ul className="flex list-none flex-col gap-2.5">
        {links.map((link) => (
          <li key={link.label}>
            <a
              href={link.href}
              target={link.external ? "_blank" : undefined}
              rel={link.external ? "noreferrer noopener" : undefined}
              className="text-sm text-muted-foreground transition-colors duration-100 hover:text-foreground"
            >
              {link.label}
            </a>
          </li>
        ))}
      </ul>
    </div>
  )
}

export function SiteFooter({ theme, onThemeChange }: SiteFooterProps) {
  return (
    <footer className="relative isolate overflow-hidden border-t border-border/50 bg-background">
      <div className="relative z-10 mx-auto max-w-7xl px-5 py-20 pb-28 sm:px-8 sm:pb-44">
        <div className="grid grid-cols-2 gap-10 sm:grid-cols-3 lg:grid-cols-[1.6fr_repeat(3,1fr)]">
          <div className="col-span-2 flex flex-col gap-4 sm:col-span-3 lg:col-span-1">
            <span className="flex items-center gap-2">
              <MangoMark className="size-6" />
              <span className="font-display text-lg font-semibold tracking-tight select-none">
                Mango Harness
              </span>
            </span>

            <p className="mb-2 max-w-56 text-sm text-muted-foreground text-pretty">
              Thin Rust daemon, native desktop app, and SwiftUI iPhone companion for coding agents.
            </p>

            <div role="group" aria-label="Theme" className="inline-flex items-center">
              {THEME_OPTIONS.map((opt) => {
                const active = theme === opt.mode
                return (
                  <button
                    key={opt.mode}
                    type="button"
                    aria-label={opt.label}
                    aria-pressed={active}
                    onClick={() => {
                      onThemeChange(opt.mode)
                    }}
                    className={cn(
                      "relative flex size-7 cursor-pointer items-center justify-center rounded-full transition-colors",
                      active
                        ? "text-foreground"
                        : "text-muted-foreground/60 hover:text-foreground",
                    )}
                  >
                    {active ? (
                      <motion.span
                        layoutId="theme-switcher-pill"
                        transition={{ type: "spring", stiffness: 500, damping: 36 }}
                        className="absolute inset-0 rounded-full bg-input/50 shadow-(--custom-shadow)"
                      />
                    ) : null}
                    {opt.icon}
                  </button>
                )
              })}
            </div>
          </div>

          <FooterLinkList title="Product" links={PRODUCT_LINKS} />
          <FooterLinkList title="Documentation" links={RESOURCE_LINKS} />

          <div className="contents sm:flex sm:flex-col sm:gap-10">
            <FooterLinkList title="Downloads" links={DOWNLOAD_LINKS} />
            <FooterLinkList title="Project" links={PROJECT_LINKS} />
          </div>
        </div>
      </div>

      <div
        aria-hidden="true"
        className="pointer-events-none relative h-32 w-full overflow-hidden sm:h-48"
      >
        <svg
          viewBox="0 0 96 48"
          className="absolute top-2 left-1/2 w-[min(960px,100%)] -translate-x-1/2 overflow-visible"
        >
          <g>
            <circle
              cx="22"
              cy="24"
              r="23.5"
              pathLength={360}
              fill="none"
              className="stroke-neutral-300 dark:stroke-[#3B3B3B]"
              strokeWidth="0.15"
              strokeDasharray="6 4"
              strokeLinecap="butt"
            />
            <circle
              cx="22"
              cy="24"
              r="23.5"
              pathLength={360}
              fill="none"
              className="mat-dash stroke-primary"
              strokeWidth="0.15"
              strokeDasharray="6 354"
              strokeLinecap="butt"
              style={{ animationDelay: "0s" }}
            />
          </g>
          <g>
            <circle
              cx="48"
              cy="24"
              r="23.5"
              pathLength={360}
              fill="none"
              className="stroke-neutral-300 dark:stroke-[#3B3B3B]"
              strokeWidth="0.15"
              strokeDasharray="6 4"
              strokeLinecap="butt"
            />
            <circle
              cx="48"
              cy="24"
              r="23.5"
              pathLength={360}
              fill="none"
              className="mat-dash stroke-primary"
              strokeWidth="0.15"
              strokeDasharray="6 354"
              strokeLinecap="butt"
              style={{ animationDelay: "-3.2s" }}
            />
          </g>
          <g>
            <circle
              cx="74"
              cy="24"
              r="23.5"
              pathLength={360}
              fill="none"
              className="stroke-neutral-300 dark:stroke-[#3B3B3B]"
              strokeWidth="0.15"
              strokeDasharray="6 4"
              strokeLinecap="butt"
            />
            <circle
              cx="74"
              cy="24"
              r="23.5"
              pathLength={360}
              fill="none"
              className="mat-dash stroke-primary"
              strokeWidth="0.15"
              strokeDasharray="6 354"
              strokeLinecap="butt"
              style={{ animationDelay: "-6.4s" }}
            />
          </g>
        </svg>
      </div>
    </footer>
  )
}
