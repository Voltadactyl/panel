import { getTranslate, title } from "@/lib/tolgee-server"
import { Suspense } from "react"

import { Backups } from "@/components/backups"
import { LoadError } from "@/components/load-error"
import type { Backup } from "@/lib/api"
import { NoAccess } from "@/components/no-access"
import { getService, may, type ServiceProps } from "@/lib/service"
import { authedApi } from "@/lib/session"

export const generateMetadata = title("Backups")

export default async function Page({ params }: ServiceProps) {
  const t = await getTranslate()

  return (
    <Suspense
      fallback={<p className="text-muted-foreground">{t("Loading…")}</p>}
    >
      <ServiceBackups params={params} />
    </Suspense>
  )
}

async function ServiceBackups({ params }: ServiceProps) {
  const result = await getService(params)
  if (!result.ok) return null
  const service = result.data
  if (!may(service, "backups")) return <NoAccess />
  const backups = await authedApi<Backup[]>(`/services/${service.id}/backups`)
  if (!backups.ok) return <LoadError message={backups.error} />
  return (
    <Backups
      id={service.id}
      backups={backups.data}
      isBusy={["backing_up", "restoring"].includes(service.status)}
      keepsRunning={!!service.wings}
      keepsPlayers={service.template === "minecraft"}
    />
  )
}
