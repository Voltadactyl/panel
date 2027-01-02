import { getTranslate } from "@/lib/tolgee-server"
import { message } from "@/lib/i18n"
import type { ServiceStatus as Status } from "@/lib/api"
import { cn } from "@/lib/utils"

const STATUSES: Record<Status, { label: string; dot: string }> = {
  running: { label: message("Running"), dot: "bg-[#2f7d4f] dark:bg-[#6cc08b]" },
  building: { label: message("Building…"), dot: "bg-primary animate-pulse" },
  installing: {
    label: message("Installing…"),
    dot: "bg-primary animate-pulse",
  },
  starting: { label: message("Starting…"), dot: "bg-primary animate-pulse" },
  stopping: { label: message("Stopping…"), dot: "bg-primary animate-pulse" },
  removing: { label: message("Removing…"), dot: "bg-primary animate-pulse" },
  moving: { label: message("Moving…"), dot: "bg-primary animate-pulse" },
  reinstalling: {
    label: message("Reinstalling…"),
    dot: "bg-primary animate-pulse",
  },
  backing_up: {
    label: message("Backing up…"),
    dot: "bg-primary animate-pulse",
  },
  restoring: { label: message("Restoring…"), dot: "bg-primary animate-pulse" },
  suspended: { label: message("Suspended"), dot: "bg-muted-foreground" },
  stopped: {
    label: message("Stopped"),
    dot: "border-2 border-muted-foreground",
  },
  crashing: { label: message("Keeps crashing"), dot: "bg-destructive" },
  failed: { label: message("Failed"), dot: "bg-destructive" },
  unknown: {
    label: message("Unreachable"),
    dot: "border-2 border-muted-foreground",
  },
}

export async function ServiceStatus({ status }: { status: Status }) {
  const t = await getTranslate()
  const { label, dot } = STATUSES[status]

  return (
    <span className="inline-flex items-center gap-2 whitespace-nowrap">
      <span aria-hidden className={cn("size-2.5 rounded-full", dot)} />
      {t(label)}
    </span>
  )
}

/** Whether something is up, in the same style as a service's status. */
export function StatusDot({
  good,
  children,
}: {
  good: boolean
  children: React.ReactNode
}) {
  return (
    <span className="inline-flex items-center gap-2 whitespace-nowrap">
      <span
        aria-hidden
        className={cn(
          "size-2.5 rounded-full",
          good ? STATUSES.running.dot : "bg-destructive"
        )}
      />
      {children}
    </span>
  )
}
