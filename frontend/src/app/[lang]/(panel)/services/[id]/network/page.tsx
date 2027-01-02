import { getTranslate, title } from "@/lib/tolgee-server"
import { Suspense } from "react"

import { saveAccess, saveAddress } from "@/app/actions"
import { NoAccess } from "@/components/no-access"
import { AccessFields } from "@/components/access-fields"
import { AddressFields, AddressStatus } from "@/components/address"
import { ActionForm } from "@/components/action-form"
import { Copyable } from "@/components/copyable"
import type { Allocation, Domain } from "@/lib/api"
import { getService, may, type ServiceProps } from "@/lib/service"
import { authedApi, serverName } from "@/lib/session"

export const generateMetadata = title("Network")

export default async function Page({ params }: ServiceProps) {
  const t = await getTranslate()

  return (
    <Suspense
      fallback={<p className="text-muted-foreground">{t("Loading…")}</p>}
    >
      <Network params={params} />
    </Suspense>
  )
}

async function Network({ params }: ServiceProps) {
  const t = await getTranslate()

  const result = await getService(params)
  if (!result.ok) return null
  const service = result.data
  if (!may(service, "admin")) return <NoAccess />
  const [allocations, domains] = await Promise.all([
    authedApi<Allocation[]>("/allocations"),
    authedApi<{ domains: Domain[] }>("/domains"),
  ])
  const { id } = service
  const isGame = service.kind === "game"
  const isBehindProxy = service.settings.ONLINE_MODE === "FALSE"

  return (
    <>
      <section>
        <h2 className="text-xl font-bold">{t("Connection")}</h2>
        <p className="mt-1 mb-3 text-muted-foreground">
          {isBehindProxy
            ? t("For the proxy, which finds this server by its name.")
            : isGame
              ? t("Where players join.")
              : t("For other services on the same node.")}
        </p>
        <dl className="border-t">
          {service.connection.map((detail) => (
            <Copyable key={detail.label} {...detail} />
          ))}
          {service.public_port && (
            <Copyable
              label={isGame ? t("Server address") : t("Public address")}
              value={
                service.join ??
                `${service.node_host ?? (await serverName())}:${service.public_port}`
              }
              secret={false}
            />
          )}
          {service.extra_ports.length > 0 && (
            <Copyable
              label={t("Extra ports")}
              value={service.extra_ports.join(", ")}
              secret={false}
            />
          )}
        </dl>
      </section>

      {isGame && service.public_port && (
        <section>
          <h2 className="text-xl font-bold">{t("Address")}</h2>
          <p className="mt-1 mb-6 max-w-xl text-muted-foreground">
            {t(
              "A name that's easier to remember than an IP address. The server keeps running when you change it."
            )}
          </p>
          <ActionForm
            action={saveAddress.bind(null, id)}
            submitLabel={t("Save address")}
            savedMessage={t("Saved")}
            className="max-w-md"
          >
            <AddressFields
              key={service.address}
              address={service.address}
              suggestion={service.name}
              domains={domains.ok ? domains.data.domains : []}
            />
          </ActionForm>
          {service.address && (
            <AddressStatus
              key={`${service.address} ${service.public_port}`}
              id={id}
            />
          )}
        </section>
      )}

      {!isBehindProxy && (
        <section>
          <h2 className="text-xl font-bold">{t("Access")}</h2>
          <p className="mt-1 mb-6 max-w-xl text-muted-foreground">
            {service.can_have_domain || isGame
              ? t("How people reach this service. Saving restarts it.")
              : t(
                  "How to reach this database from outside the server. Saving restarts it."
                )}
          </p>
          <ActionForm
            action={saveAccess.bind(null, id)}
            submitLabel={t("Save and restart")}
            savedMessage={t("Saved")}
            className="max-w-md"
          >
            <AccessFields
              withDomain={service.can_have_domain}
              isGame={isGame}
              domain={service.domain}
              publicPort={service.public_port}
              extraPorts={service.egg ? service.extra_ports : undefined}
              node={service.node_id}
              allocations={allocations.ok ? allocations.data : []}
            />
          </ActionForm>
        </section>
      )}
    </>
  )
}
