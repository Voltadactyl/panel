import { ArchiveIcon } from "@hugeicons/core-free-icons"

import { backUp, removeBackup, restoreBackup } from "@/app/actions"
import { ActionButton } from "@/components/action-button"
import { LocalTime } from "@/components/local-time"
import { RemoveButton } from "@/components/remove-button"
import { buttonVariants } from "@/components/ui/button"
import type { Backup } from "@/lib/api"
import { formatBytes } from "@/lib/format"
import { cn } from "@/lib/utils"

/** The copies of a service's data. */
export function Backups({
  id,
  backups,
  isBusy,
  keepsPlayers,
  keepsRunning,
}: {
  id: number
  backups: Backup[]
  isBusy: boolean
  /** Whether it can go on while it's backed up. */
  keepsPlayers: boolean
  /** Wings copies the files while the game runs. */
  keepsRunning: boolean
}) {
  return (
    <section>
      <div className="mb-6 flex flex-wrap items-start justify-between gap-x-8 gap-y-4">
        <div>
          <h2 className="text-xl font-bold">Backups</h2>
          <p className="mt-1 max-w-xl text-muted-foreground">
            Copies of all of this service&apos;s data.{" "}
            {keepsPlayers
              ? "Players can keep playing while one is made."
              : keepsRunning
                ? "It keeps running while one is made."
                : "The service freezes while one is made."}{" "}
            Add a schedule to make them automatically.
          </p>
        </div>
        {!isBusy && (
          <ActionButton
            action={backUp.bind(null, id)}
            label="Back up now"
            icon={ArchiveIcon}
          />
        )}
      </div>
      {backups.length === 0 ? (
        <p className="text-muted-foreground">No backups yet.</p>
      ) : (
        <ul className="border-t">
          {backups.map((backup) => (
            <li
              key={backup.id}
              className="flex flex-wrap items-center justify-between gap-x-6 gap-y-3 border-b py-3"
            >
              <div className="min-w-0">
                <p className="font-semibold">
                  <LocalTime at={backup.created_at} />
                </p>
                <p className="text-sm break-words text-muted-foreground">
                  {describe(backup)}
                </p>
              </div>
              {backup.finished && (
                <div className="flex items-center gap-2">
                  {!backup.error && (
                    <>
                      <a
                        href={`/backups/${id}/${backup.id}`}
                        download
                        className={cn(buttonVariants({ variant: "outline" }))}
                      >
                        Download
                      </a>
                      <RemoveButton
                        verb="Restore"
                        isDestructive={false}
                        disabled={isBusy}
                        name="this backup"
                        action={restoreBackup.bind(null, id, backup.id)}
                        label="Replace data"
                        description="This stops the service and replaces all of its data with this backup. Anything newer is lost, unless you back it up first."
                      />
                    </>
                  )}
                  <RemoveButton
                    name="this backup"
                    disabled={isBusy}
                    action={removeBackup.bind(null, id, backup.id)}
                    label="Delete backup"
                    description="This permanently deletes the backup. The service itself doesn't change."
                  />
                </div>
              )}
            </li>
          ))}
        </ul>
      )}
    </section>
  )
}

function describe(backup: Backup): string {
  if (!backup.finished) return "Being made…"
  if (backup.error) return `Failed: ${backup.error}`
  const place = backup.bucket
    ? `in the bucket ${backup.bucket}`
    : `on ${backup.node}`
  const size = formatBytes(backup.size ?? 0)
  return `${size}, ${place}${backup.automatic ? ", by a schedule" : ""}`
}
