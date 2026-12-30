import type { Metadata } from "next"
import { Suspense } from "react"

import { Databases } from "@/components/databases"
import { LoadError } from "@/components/load-error"
import type { Databases as Data, Template } from "@/lib/api"
import { getService, type ServiceProps } from "@/lib/service"
import { authedApi } from "@/lib/session"

export const metadata: Metadata = { title: "Databases" }

export default function Page({ params }: ServiceProps) {
  return (
    <Suspense fallback={<p className="text-muted-foreground">Loading…</p>}>
      <ServiceDatabases params={params} />
    </Suspense>
  )
}

async function ServiceDatabases({ params }: ServiceProps) {
  const result = await getService(params)
  if (!result.ok) return null
  const service = result.data
  const templates = await authedApi<Template[]>("/templates")
  const template = templates.ok
    ? templates.data.find(({ id }) => id === service.template)
    : undefined
  const databases = await authedApi<Data>(`/services/${service.id}/databases`)
  if (!databases.ok) return <LoadError message={databases.error} />
  if (template?.kind === "database" && !databases.data.databases.length) {
    return (
      <section>
        <h2 className="text-xl font-bold">Databases</h2>
        <p className="mt-1 max-w-xl text-muted-foreground">
          This service is a database itself. How to connect to it is under
          Network.
        </p>
      </section>
    )
  }
  return <Databases id={service.id} data={databases.data} />
}
