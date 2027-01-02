import { getTranslate, title } from "@/lib/tolgee-server"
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

export const generateMetadata = title("Manage")

export default async function Page({ params }: ServiceProps) {
  const t = await getTranslate()

  return (
    <Suspense
      fallback={<p className="text-muted-foreground">{t("Loading…")}</p>}
    >
      <ManageService params={params} />
    </Suspense>
  )
}

async function ManageService({ params }: ServiceProps) {
  const t = await getTranslate()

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
    ? t(", including the databases of {names}", {
        names: service.used_by.join(", "),
      })
    : ""

  return (
    <>
      <section>
        <h2 className="text-xl font-bold">{t("Manage")}</h2>
        <dl className="mt-3 border-t">
          <Manage
            title={status === "suspended" ? t("Unsuspend") : t("Suspend")}
            description={
              status === "suspended"
                ? t("Lets it run again. Start it yourself afterwards.")
                : t(
                    "Stops it and keeps anyone from starting it. Its data stays."
                  )
            }
          >
            {status === "suspended" ? (
              <ActionButton
                action={unsuspendService.bind(null, id)}
                label={t("Unsuspend")}
              />
            ) : (
              <ActionButton
                action={suspendService.bind(null, id)}
                label={t("Suspend")}
              />
            )}
          </Manage>
          {status !== "suspended" && (
            <Manage
              title={t("Reinstall")}
              description={t(
                "Deletes its data and starts over with the same settings and passwords."
              )}
            >
              <RemoveButton
                verb="Reinstall"
                name={name}
                action={reinstallService.bind(null, id)}
                label={t("Delete data and reinstall")}
                description={t(
                  "This permanently deletes all of the service's data{lost}. Its settings, passwords and backups stay.",
                  { lost }
                )}
              />
            </Manage>
          )}
          <Manage
            title={t("Remove")}
            description={t(
              "Deletes the service, all of its data and its backups."
            )}
          >
            <RemoveButton
              asText
              name={name}
              action={removeService.bind(null, id)}
              label={t("Remove service")}
              description={t(
                "This permanently deletes the service, all of its data{lost} and its backups.",
                { lost }
              )}
            />
          </Manage>
        </dl>
      </section>
      {otherNodes.length > 0 && status !== "moving" && (
        <section>
          <h2 className="text-xl font-bold">{t("Move to another node")}</h2>
          <p className="mt-1 mb-6 max-w-xl text-muted-foreground">
            {t(
              "Stops the service, copies it with its data and starts it there. The old copy is only deleted once the new one runs. Services on different nodes can't reach each other by name."
            )}
            {service.domain &&
              ` ${t("Point the domain to the new server afterwards.")}`}
            {service.extra_ports.length > 0 &&
              ` ${t("Choose new extra ports under Network afterwards.")}`}
          </p>
          {service.move_error && (
            <p
              role="alert"
              className="mb-6 border-l-4 border-destructive bg-muted p-4 break-words"
            >
              <span className="font-semibold">
                {t("Moving it failed, so it stayed here.")}
              </span>{" "}
              {service.move_error}
            </p>
          )}
          <ActionForm
            action={moveService.bind(null, id)}
            submitLabel={t("Move service")}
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
