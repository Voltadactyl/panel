import type { Metadata } from "next"
import { Suspense } from "react"

import { NoAccess } from "@/components/no-access"
import { LoadError } from "@/components/load-error"
import { Schedules } from "@/components/schedules"
import type { Schedule } from "@/lib/api"
import { getService, may, type ServiceProps } from "@/lib/service"
import { authedApi } from "@/lib/session"

export const metadata: Metadata = { title: "Schedules" }

export default function Page({ params }: ServiceProps) {
  return (
    <Suspense fallback={<p className="text-muted-foreground">Loading…</p>}>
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
