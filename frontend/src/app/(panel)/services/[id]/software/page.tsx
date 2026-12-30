import type { Metadata } from "next"
import { Suspense } from "react"

import { LoadError } from "@/components/load-error"
import { Software } from "@/components/software"
import type { Software as Data } from "@/lib/api"
import { NoAccess } from "@/components/no-access"
import { getService, may, type ServiceProps } from "@/lib/service"
import { authedApi } from "@/lib/session"

export const metadata: Metadata = { title: "Software" }

export default function Page({ params }: ServiceProps) {
  return (
    <Suspense fallback={<p className="text-muted-foreground">Loading…</p>}>
      <ServiceSoftware params={params} />
    </Suspense>
  )
}

async function ServiceSoftware({ params }: ServiceProps) {
  const result = await getService(params)
  if (!result.ok) return null
  const service = result.data
  if (!may(service, "software")) return <NoAccess />
  if (!service.has_software) {
    return (
      <p className="text-muted-foreground">
        Only Minecraft servers and proxies have this.
      </p>
    )
  }
  const software = await authedApi<Data>(`/services/${service.id}/software`)
  if (!software.ok) return <LoadError message={software.error} />
  return <Software id={service.id} software={software.data} />
}
