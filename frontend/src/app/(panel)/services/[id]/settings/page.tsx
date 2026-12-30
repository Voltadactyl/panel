import type { Metadata } from "next"
import { Suspense } from "react"

import { saveSettings } from "@/app/actions"
import { NoAccess } from "@/components/no-access"
import { ActionForm } from "@/components/action-form"
import {
  GameFields,
  LimitFields,
  VariablesField,
} from "@/components/settings-fields"
import { Properties } from "@/components/properties"
import type { ServiceDetails, Template } from "@/lib/api"
import { getService, may, type ServiceProps } from "@/lib/service"
import { authedApi } from "@/lib/session"

export const metadata: Metadata = { title: "Settings" }

export default function Page({ params }: ServiceProps) {
  return (
    <Suspense fallback={<p className="text-muted-foreground">Loading…</p>}>
      <Settings params={params} />
    </Suspense>
  )
}

async function Settings({ params }: ServiceProps) {
  const result = await getService(params)
  if (!result.ok) return null
  const service = result.data
  const canChangeProperties = service.has_properties && may(service, "files")
  if (!may(service, "admin") && !canChangeProperties) return <NoAccess />
  return (
    <>
      {may(service, "admin") && <ServiceSettings service={service} />}
      {canChangeProperties && (
        <Properties
          id={service.id}
          canRestart={
            may(service, "power") &&
            ["running", "crashing"].includes(service.status)
          }
        />
      )}
    </>
  )
}

/** The settings that the panel keeps, which only admins can change. */
async function ServiceSettings({ service }: { service: ServiceDetails }) {
  const templates = await authedApi<Template[]>("/templates")
  const template = templates.ok
    ? templates.data.find(({ id }) => id === service.template)
    : undefined
  const { id } = service
  const settings = service.egg_settings ?? template?.settings

  return (
    <section>
      <h2 className="text-xl font-bold">Settings</h2>
      <p className="mt-1 mb-6 max-w-xl text-muted-foreground">
        Saving restarts the service.
        {service.variables !== null &&
          " Only files in the image's data volumes are kept."}
      </p>
      <ActionForm
        action={saveSettings.bind(null, id)}
        submitLabel="Save and restart"
        savedMessage="Saved"
        className="max-w-md"
      >
        {service.variables !== null && (
          <VariablesField defaultValue={service.variables} />
        )}
        {settings && (
          <GameFields
            // These are under Software.
            settings={settings.filter(
              ({ name }) =>
                !service.has_software || !["TYPE", "VERSION"].includes(name)
            )}
            values={service.settings}
          />
        )}
        <LimitFields
          memory={service.memory_mb}
          needsMemory={!!service.egg}
          cpus={service.cpus}
          disk={service.disk_mb}
          diskUsed={service.disk_used}
          onlyDisk={!!service.stack}
        />
      </ActionForm>
    </section>
  )
}
