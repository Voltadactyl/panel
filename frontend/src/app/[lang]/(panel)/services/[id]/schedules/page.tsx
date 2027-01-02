import { getTranslate, title } from "@/lib/tolgee-server"
import { Suspense } from "react"

import { NoAccess } from "@/components/no-access"
import { LoadError } from "@/components/load-error"
import { Schedules } from "@/components/schedules"
import type { Schedule } from "@/lib/api"
import { getService, may, type ServiceProps } from "@/lib/service"
import { authedApi } from "@/lib/session"

export const generateMetadata = title("Schedules")

export default async function Page({ params }: ServiceProps) {
  const t = await getTranslate()

  return (
    <Suspense
      fallback={<p className="text-muted-foreground">{t("Loading…")}</p>}
    >
      <ServiceSchedules params={params} />
    </Suspense>
  )
}

async function ServiceSchedules({ params }: ServiceProps) {
  const result = await getService(params)
  if (!result.ok) return null
  const service = result.data
  if (!may(service, "schedules")) return <NoAccess />
  const schedules = await authedApi<Schedule[]>(
    `/services/${service.id}/schedules`
  )
  if (!schedules.ok) return <LoadError message={schedules.error} />

  return (
    <Schedules
      id={service.id}
      schedules={schedules.data}
      isGame={service.kind === "game"}
      permissions={service.permissions}
    />
  )
}
