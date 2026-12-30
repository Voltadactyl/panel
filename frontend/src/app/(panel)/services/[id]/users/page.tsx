import type { Metadata } from "next"
import { Suspense } from "react"

import { LoadError } from "@/components/load-error"
import { Members } from "@/components/members"
import type { Member } from "@/lib/api"
import { NoAccess } from "@/components/no-access"
import { getService, may, type ServiceProps } from "@/lib/service"
import { authedApi } from "@/lib/session"

export const metadata: Metadata = { title: "Users" }

export default function Page({ params }: ServiceProps) {
  return (
    <Suspense fallback={<p className="text-muted-foreground">Loading…</p>}>
      <ServiceUsers params={params} />
    </Suspense>
  )
}

async function ServiceUsers({ params }: ServiceProps) {
  const result = await getService(params)
  if (!result.ok) return null
  const service = result.data
  if (!may(service, "admin")) return <NoAccess />
  const members = await authedApi<Member[]>(`/services/${service.id}/members`)
  if (!members.ok) return <LoadError message={members.error} />
  return <Members id={service.id} members={members.data} />
}
