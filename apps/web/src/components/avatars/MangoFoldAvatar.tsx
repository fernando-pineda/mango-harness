import { useLayoutEffect, useRef } from "react"
import { cn } from "@/lib/cn"
import {
  registerFoldAvatar,
  setFoldAvatarHovered,
  triggerFoldAvatarBounce,
  unregisterFoldAvatar,
  updateFoldAvatar,
  updateFoldAvatarSize,
  type AvatarHandle,
} from "./fold-manager"
import {
  DEFAULT_HEX,
  FOLD_EYES,
  type FoldEyesId,
  type FoldShapeId,
  type FoldShapeInput,
} from "./fold-math"

export interface MangoFoldAvatarProps {
  readonly shape: FoldShapeId | FoldShapeInput | (string & {})
  readonly eyes?: FoldEyesId | (string & {})
  readonly hoverEyes?: FoldEyesId | (string & {})
  readonly color?: string
  readonly size?: number
  readonly responsive?: boolean
  readonly animated?: boolean
  readonly sleeping?: boolean
  readonly trackPointer?: boolean
  readonly interactive?: boolean
  readonly seed?: string | number
  readonly className?: string
  readonly ariaLabel?: string
}

export function MangoFoldAvatar({
  shape,
  eyes = "neutral",
  hoverEyes,
  color = DEFAULT_HEX,
  size = 64,
  responsive = false,
  animated = true,
  sleeping = false,
  trackPointer = true,
  interactive = true,
  seed,
  className,
  ariaLabel,
}: MangoFoldAvatarProps) {
  const canvasRef = useRef<HTMLCanvasElement | null>(null)
  const handleRef = useRef<AvatarHandle | null>(null)
  const initialConfigRef = useRef({
    shape,
    eyes,
    hoverEyes,
    color,
    size,
    responsive,
    animated,
    sleeping,
    trackPointer,
    seed,
  })

  useLayoutEffect(() => {
    const canvas = canvasRef.current
    if (!canvas) return
    const cfg = initialConfigRef.current

    let width = cfg.size
    let height = cfg.size
    if (cfg.responsive) {
      const rect = canvas.getBoundingClientRect()
      if (rect.width > 0 && rect.height > 0) {
        width = rect.width
        height = rect.height
      }
    }

    const handle = registerFoldAvatar(canvas, {
      shape: cfg.shape,
      eyes: cfg.eyes,
      hoverEyes: cfg.hoverEyes,
      color: cfg.color,
      width,
      height,
      animated: cfg.animated,
      sleeping: cfg.sleeping,
      trackPointer: cfg.trackPointer,
      seed: cfg.seed,
    })
    handleRef.current = handle

    return () => {
      if (handle) {
        unregisterFoldAvatar(handle)
      }
      handleRef.current = null
    }
  }, [])

  useLayoutEffect(() => {
    const handle = handleRef.current
    const canvas = canvasRef.current
    if (!handle || !canvas || !responsive || typeof ResizeObserver === "undefined") return

    const resizeObserver = new ResizeObserver((entries) => {
      const first = entries[0]
      if (!first) return
      const { width: nextW, height: nextH } = first.contentRect
      if (nextW > 0 && nextH > 0) {
        updateFoldAvatarSize(handle, nextW, nextH)
      }
    })
    resizeObserver.observe(canvas)

    return () => {
      resizeObserver.disconnect()
    }
  }, [responsive])

  useLayoutEffect(() => {
    const handle = handleRef.current
    if (!handle) return
    const canvas = canvasRef.current
    let width = size
    let height = size
    if (responsive && canvas) {
      const rect = canvas.getBoundingClientRect()
      if (rect.width > 0 && rect.height > 0) {
        width = rect.width
        height = rect.height
      }
    }
    updateFoldAvatar(handle, {
      shape,
      eyes,
      hoverEyes,
      color,
      width,
      height,
      animated,
      sleeping,
      trackPointer,
      seed,
    })
  }, [shape, eyes, hoverEyes, color, size, responsive, animated, sleeping, trackPointer, seed])

  const handlePointerEnter = interactive
    ? () => {
        const handle = handleRef.current
        if (handle) setFoldAvatarHovered(handle, true)
      }
    : undefined

  const handlePointerLeave = interactive
    ? () => {
        const handle = handleRef.current
        if (handle) setFoldAvatarHovered(handle, false)
      }
    : undefined

  const handleClick = interactive
    ? () => {
        const handle = handleRef.current
        if (handle) triggerFoldAvatarBounce(handle, FOLD_EYES)
      }
    : undefined

  return (
    <canvas
      ref={canvasRef}
      style={responsive ? undefined : { width: size, height: size }}
      className={cn(
        "block shrink-0 select-none",
        responsive && "h-full w-full",
        interactive && "cursor-pointer",
        className,
      )}
      onPointerEnter={handlePointerEnter}
      onPointerLeave={handlePointerLeave}
      onClick={handleClick}
      role={ariaLabel ? "img" : undefined}
      aria-label={ariaLabel}
      aria-hidden={ariaLabel ? undefined : true}
    />
  )
}
