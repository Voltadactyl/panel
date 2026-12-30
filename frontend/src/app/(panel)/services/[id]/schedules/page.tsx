import type { Metadata } from "next"
import { Suspense } from "react"

import { LoadError } from "@/components/load-error"
import { Schedules } from "@/components/schedules"
import type { Schedule, Template } from "@/lib/api"
import { getService, type ServiceProps } from "@/lib/service"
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
  const [schedules, templates] = await Promise.all([
    authedApi<Schedule[]>(`/services/${service.id}/schedules`),
    authedApi<Template[]>("/templates"),
  ])
  if (!schedules.ok) return <LoadError message={schedules.error} />
  const template = templates.ok
    ? templates.data.find(({ id }) => id === service.template)
    : undefined

  return (
    <Schedules
      id={service.id}
      schedules={schedules.data}
      isGame={template?.kind === "game"}
    />
  )
}
