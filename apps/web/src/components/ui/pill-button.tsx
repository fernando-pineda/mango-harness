import type { ReactNode } from "react"
import { motion } from "motion/react"
import { cn } from "@/lib/cn"

type PillVariant = "primary" | "secondary" | "ghost"
type PillSize = "sm" | "md" | "icon"

const VARIANT_CLASSES: Record<PillVariant, string> = {
  primary:
    "bg-neutral-800 dark:bg-neutral-100 text-primary-foreground shadow-[var(--custom-shadow-primary)] hover:bg-neutral-700 dark:hover:bg-neutral-200",
  secondary:
    "bg-secondary text-secondary-foreground shadow-[var(--custom-shadow-secondary)] hover:bg-secondary/80 dark:hover:bg-muted-foreground/25",
  ghost:
    "text-muted-foreground hover:bg-muted hover:text-foreground",
}

const SIZE_CLASSES: Record<PillSize, string> = {
  sm: "h-8 px-3 text-sm gap-1.5",
  md: "h-10 px-4 text-[15px] gap-2",
  icon: "size-8",
}

interface PillLinkProps {
  readonly href: string
  readonly children: ReactNode
  readonly variant?: PillVariant
  readonly size?: PillSize
  readonly className?: string
  readonly external?: boolean
  readonly ariaLabel?: string
}

export function PillLink({
  href,
  children,
  variant = "primary",
  size = "md",
  className,
  external = false,
  ariaLabel,
}: PillLinkProps) {
  return (
    <motion.a
      href={href}
      aria-label={ariaLabel}
      target={external ? "_blank" : undefined}
      rel={external ? "noreferrer noopener" : undefined}
      whileTap={{ scale: 0.97 }}
      className={cn(
        "inline-flex shrink-0 cursor-pointer items-center justify-center rounded-full font-medium whitespace-nowrap transition-colors outline-none select-none focus-visible:ring-2 focus-visible:ring-ring/50",
        VARIANT_CLASSES[variant],
        SIZE_CLASSES[size],
        className,
      )}
    >
      {children}
    </motion.a>
  )
}
