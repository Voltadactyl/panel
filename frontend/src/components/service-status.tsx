import type { ServiceStatus as Status } from "@/lib/api"
import { cn } from "@/lib/utils"

const STATUSES: Record<Status, { label: string; dot: string }> = {
  running: { label: "Running", dot: "bg-[#2f7d4f] dark:bg-[#6cc08b]" },
  building: { label: "Building…", dot: "bg-primary animate-pulse" },
  installing: { label: "Installing…", dot: "bg-primary animate-pulse" },
  starting: { label: "Starting…", dot: "bg-primary animate-pulse" },
  stopping: { label: "Stopping…", dot: "bg-primary animate-pulse" },
  removing: { label: "Removing…", dot: "bg-primary animate-pulse" },
  moving: { label: "Moving…", dot: "bg-primary animate-pulse" },
  reinstalling: { label: "Reinstalling…", dot: "bg-primary animate-pulse" },
  backing_up: { label: "Backing up…", dot: "bg-primary animate-pulse" },
  restoring: { label: "Restoring…", dot: "bg-primary animate-pulse" },
  suspended: { label: "Suspended", dot: "bg-muted-foreground" },
  stopped: { label: "Stopped", dot: "border-2 border-muted-foreground" },
  crashing: { label: "Keeps crashing", dot: "bg-destructive" },
  failed: { label: "Failed", dot: "bg-destructive" },
  unknown: { label: "Unreachable", dot: "border-2 border-muted-foreground" },
}

export function ServiceStatus({ status }: { status: Status }) {
  const { label, dot } = STATUSES[status]

  return (
    <span className="inline-flex items-center gap-2 whitespace-nowrap">
      <span aria-hidden className={cn("size-2.5 rounded-full", dot)} />
      {label}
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
