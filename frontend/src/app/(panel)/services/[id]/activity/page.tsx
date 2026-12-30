import type { Metadata } from "next"
import { Suspense } from "react"

import { ActivityList } from "@/components/activity-list"
import { NoAccess } from "@/components/no-access"
import { getService, may, type ServiceProps } from "@/lib/service"

export const metadata: Metadata = { title: "Activity" }

type Props = ServiceProps & { searchParams: Promise<{ before?: string }> }

export default function Page({ params, searchParams }: Props) {
  return (
    <Suspense fallback={<p className="text-muted-foreground">Loading…</p>}>
      <ServiceActivity params={params} searchParams={searchParams} />
    </Suspense>
  )
}

async function ServiceActivity({ params, searchParams }: Props) {
  const result = await getService(params)
  if (!result.ok) return null
  const service = result.data
  if (!may(service, "activity")) return <NoAccess />
  return (
    <section>
      <h2 className="mb-4 text-xl font-bold">Activity</h2>
      <ActivityList
        source={`/services/${service.id}/activity`}
        page={`/services/${service.id}/activity`}
        searchParams={searchParams}
      />
    </section>
  )
}
