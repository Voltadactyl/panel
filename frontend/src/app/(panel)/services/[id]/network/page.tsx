import type { Metadata } from "next"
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

export const metadata: Metadata = { title: "Network" }

export default function Page({ params }: ServiceProps) {
  return (
    <Suspense fallback={<p className="text-muted-foreground">Loading…</p>}>
      <Network params={params} />
    </Suspense>
  )
}

async function Network({ params }: ServiceProps) {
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
        <h2 className="text-xl font-bold">Connection</h2>
        <p className="mt-1 mb-3 text-muted-foreground">
          {isBehindProxy
            ? "For the proxy, which finds this server by its name."
            : isGame
              ? "Where players join."
              : "For other services on the same node."}
        </p>
        <dl className="border-t">
          {service.connection.map((detail) => (
            <Copyable key={detail.label} {...detail} />
          ))}
          {service.public_port && (
            <Copyable
              label={isGame ? "Server address" : "Public address"}
              value={
                service.join ??
                `${service.node_host ?? (await serverName())}:${service.public_port}`
              }
              secret={false}
            />
          )}
          {service.extra_ports.length > 0 && (
            <Copyable
              label="Extra ports"
              value={service.extra_ports.join(", ")}
              secret={false}
            />
          )}
        </dl>
      </section>

      {isGame && service.public_port && (
        <section>
          <h2 className="text-xl font-bold">Address</h2>
          <p className="mt-1 mb-6 max-w-xl text-muted-foreground">
            A name that&apos;s easier to remember than an IP address. The server
            keeps running when you change it.
          </p>
          <ActionForm
            action={saveAddress.bind(null, id)}
            submitLabel="Save address"
            savedMessage="Saved"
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
          <h2 className="text-xl font-bold">Access</h2>
          <p className="mt-1 mb-6 max-w-xl text-muted-foreground">
            {service.can_have_domain || isGame
              ? "How people reach this service. Saving restarts it."
              : "How to reach this database from outside the server. Saving restarts it."}
          </p>
          <ActionForm
            action={saveAccess.bind(null, id)}
            submitLabel="Save and restart"
            savedMessage="Saved"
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
