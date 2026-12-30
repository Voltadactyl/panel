import type { Metadata } from "next"
import { Suspense } from "react"

import {
  moveService,
  reinstallService,
  removeService,
  suspendService,
  unsuspendService,
} from "@/app/actions"
import { NoAccess } from "@/components/no-access"
import { AccessFields } from "@/components/access-fields"
import { ActionButton } from "@/components/action-button"
import { ActionForm } from "@/components/action-form"
import { RemoveButton } from "@/components/remove-button"
import type { Allocation, Node } from "@/lib/api"
import { getService, may, type ServiceProps } from "@/lib/service"
import { authedApi } from "@/lib/session"

export const metadata: Metadata = { title: "Manage" }

export default function Page({ params }: ServiceProps) {
  return (
    <Suspense fallback={<p className="text-muted-foreground">Loading…</p>}>
      <ManageService params={params} />
    </Suspense>
  )
}

async function ManageService({ params }: ServiceProps) {
  const result = await getService(params)
  if (!result.ok) return null
  const service = result.data
  if (!may(service, "admin")) return <NoAccess />
  const [allocations, nodes] = await Promise.all([
    authedApi<Allocation[]>("/allocations"),
    authedApi<Node[]>("/nodes"),
  ])
  const { id, name, status } = service
  const isGame = service.kind === "game"
  const isBehindProxy = service.settings.ONLINE_MODE === "FALSE"
  // Services can't move to or from Wings yet.
  const otherNodes =
    nodes.ok && !service.wings
      ? nodes.data.filter(({ id, wings }) => id !== service.node_id && !wings)
      : []
  // What else is gone if its data is deleted.
  const lost = service.used_by.length
    ? `, including the databases of ${service.used_by.join(", ")}`
    : ""

  return (
    <>
      <section>
        <h2 className="text-xl font-bold">Manage</h2>
        <dl className="mt-3 border-t">
          <Manage
            title={status === "suspended" ? "Unsuspend" : "Suspend"}
            description={
              status === "suspended"
                ? "Lets it run again. Start it yourself afterwards."
                : "Stops it and keeps anyone from starting it. Its data stays."
            }
          >
            {status === "suspended" ? (
              <ActionButton
                action={unsuspendService.bind(null, id)}
                label="Unsuspend"
              />
            ) : (
              <ActionButton
                action={suspendService.bind(null, id)}
                label="Suspend"
              />
            )}
          </Manage>
          {status !== "suspended" && (
            <Manage
              title="Reinstall"
              description="Deletes its data and starts over with the same settings and passwords."
            >
              <RemoveButton
                verb="Reinstall"
                name={name}
                action={reinstallService.bind(null, id)}
                label="Delete data and reinstall"
                description={`This permanently deletes all of the service's data${lost}. Its settings, passwords and backups stay.`}
              />
            </Manage>
          )}
          <Manage
            title="Remove"
            description="Deletes the service, all of its data and its backups."
          >
            <RemoveButton
              asText
              name={name}
              action={removeService.bind(null, id)}
              label="Remove service"
              description={`This permanently deletes the service, all of its data${lost} and its backups.`}
            />
          </Manage>
        </dl>
      </section>
      {otherNodes.length > 0 && status !== "moving" && (
        <section>
          <h2 className="text-xl font-bold">Move to another node</h2>
          <p className="mt-1 mb-6 max-w-xl text-muted-foreground">
            Stops the service, copies it with its data and starts it there. The
            old copy is only deleted once the new one runs. Services on
            different nodes can&apos;t reach each other by name.
            {service.domain &&
              " Point the domain to the new server afterwards."}
            {service.extra_ports.length > 0 &&
              " Choose new extra ports under Network afterwards."}
          </p>
          {service.move_error && (
            <p
              role="alert"
              className="mb-6 border-l-4 border-destructive bg-muted p-4 break-words"
            >
              <span className="font-semibold">
                Moving it failed, so it stayed here.
              </span>{" "}
              {service.move_error}
            </p>
          )}
          <ActionForm
            action={moveService.bind(null, id)}
            submitLabel="Move service"
            className="max-w-md"
          >
            <AccessFields
              withDomain={false}
              withPort={!isBehindProxy}
              isMove
              isGame={isGame}
              nodes={otherNodes}
              allocations={allocations.ok ? allocations.data : []}
            />
          </ActionForm>
        </section>
      )}
    </>
  )
}

function Manage({
  title,
  description,
  children,
}: {
  title: string
  description: string
  children: React.ReactNode
}) {
  return (
    <div className="flex flex-wrap items-center justify-between gap-x-8 gap-y-3 border-b py-4">
      <div className="max-w-xl">
        <dt className="font-medium">{title}</dt>
        <dd className="text-sm text-muted-foreground">{description}</dd>
      </div>
      <dd>{children}</dd>
    </div>
  )
}
