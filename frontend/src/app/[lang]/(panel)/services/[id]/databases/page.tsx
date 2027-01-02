import { getTranslate, title } from "@/lib/tolgee-server"
import { Suspense } from "react"

import { NoAccess } from "@/components/no-access"
import { Databases } from "@/components/databases"
import { LoadError } from "@/components/load-error"
import type { Databases as Data } from "@/lib/api"
import { getService, may, type ServiceProps } from "@/lib/service"
import { authedApi } from "@/lib/session"

export const generateMetadata = title("Databases")

export default async function Page({ params }: ServiceProps) {
  const t = await getTranslate()

  return (
    <Suspense
      fallback={<p className="text-muted-foreground">{t("Loading…")}</p>}
    >
      <ServiceDatabases params={params} />
    </Suspense>
  )
}

async function ServiceDatabases({ params }: ServiceProps) {
  const t = await getTranslate()

  const result = await getService(params)
  if (!result.ok) return null
  const service = result.data
  if (!may(service, "databases")) return <NoAccess />
  const databases = await authedApi<Data>(`/services/${service.id}/databases`)
  if (!databases.ok) return <LoadError message={databases.error} />
  if (service.kind === "database" && !databases.data.databases.length) {
    return (
      <section>
        <h2 className="text-xl font-bold">{t("Databases")}</h2>
        <p className="mt-1 max-w-xl text-muted-foreground">
          {t(
            "This service is a database itself. How to connect to it is under Network."
          )}
        </p>
      </section>
    )
  }
  return <Databases id={service.id} data={databases.data} />
}
