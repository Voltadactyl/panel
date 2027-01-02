import { getTranslate, title } from "@/lib/tolgee-server"
import { Suspense } from "react"

import { AddService } from "@/components/add-service"
import { AutoRefresh } from "@/components/auto-refresh"
import { LoadError } from "@/components/load-error"
import { ServiceTable } from "@/components/service-table"
import type { Service, Template } from "@/lib/api"
import { authedApi } from "@/lib/session"

export const generateMetadata = title("All services")

export default async function AdminServicesPage() {
  const t = await getTranslate()

  return (
    <>
      <h1 className="wordmark mb-3 text-4xl">{t("All services")}</h1>
      <p className="mb-8 max-w-xl text-muted-foreground">
        {t(
          "Only admins can add services. Give other people access on the service's Users page."
        )}
      </p>
      <Suspense
        fallback={
          <p className="text-muted-foreground">{t("Loading services…")}</p>
        }
      >
        <Services />
      </Suspense>
    </>
  )
}

async function Services() {
  const [services, templates] = await Promise.all([
    authedApi<Service[]>("/services"),
    authedApi<Template[]>("/templates"),
  ])
  if (!templates.ok) return <LoadError message={templates.error} />
  if (!services.ok) return <LoadError message={services.error} />

  return (
    <>
      {/* Without their settings, which are a lot for all eggs together. */}
      <AddService
        templates={templates.data.map(
          ({ id, name, description, kind, group }) => ({
            id,
            name,
            description,
            kind,
            group,
          })
        )}
      />
      <AutoRefresh seconds={5} />
      {services.data.length > 0 && (
        <div className="mt-10">
          <ServiceTable services={services.data} />
        </div>
      )}
    </>
  )
}
