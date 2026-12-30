import { HugeiconsIcon, type IconSvgElement } from "@hugeicons/react"

/** An icon beside text that already says what it means. */
export function Icon({
  icon,
  className,
}: {
  icon: IconSvgElement
  className?: string
}) {
  return (
    <HugeiconsIcon
      icon={icon}
      strokeWidth={2}
      className={className}
      aria-hidden
    />
  )
}
