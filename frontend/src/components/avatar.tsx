import { UserCircleIcon } from "@hugeicons/core-free-icons"

import { Icon } from "@/components/icon"
import { cn } from "@/lib/utils"

/** Someone's profile picture, or an icon if they have none. */
export function Avatar({
  id,
  picture,
  className = "size-8",
}: {
  id?: number
  picture?: string | null
  className?: string
}) {
  if (!id || !picture)
    return <Icon icon={UserCircleIcon} className={cn("shrink-0", className)} />
  return (
    // eslint-disable-next-line @next/next/no-img-element -- already small, and private
    <img
      src={`/pictures/${id}?v=${picture}`}
      alt=""
      className={cn("shrink-0 rounded-full object-cover", className)}
    />
  )
}
