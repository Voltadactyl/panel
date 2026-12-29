import type { Metadata } from "next"
import { notFound } from "next/navigation"
import { Suspense } from "react"

import {
  moveService,
  reinstallService,
  removeService,
  restartService,
  saveAccess,
  saveSettings,
  saveSource,
  deployService,
  startService,
  stopService,
  suspendService,
  unsuspendService,
} from "@/app/actions"
import { AccessFields } from "@/components/access-fields"
import { ActionButton } from "@/components/action-button"
import { ActionForm } from "@/components/action-form"
import { AutoRefresh } from "@/components/auto-refresh"
import { Copyable } from "@/components/copyable"
import { Databases as DatabaseList } from "@/components/databases"
import { LoadError } from "@/components/load-error"
import { Logs } from "@/components/logs"
import { RemoveButton } from "@/components/remove-button"
import {
  GameFields,
  SourceFields,
  LimitFields,
  VariablesField,
} from "@/components/settings-fields"
import { ServiceStatus } from "@/components/service-status"
import { Terminal } from "@/components/terminal"
import type {
  Allocation,
  Databases,
  Node,
  Source,
  Template,
  ServiceDetails,
} from "@/lib/api"
import { formatDate } from "@/lib/format"
import { authedApi, serverName } from "@/lib/session"

export const metadata: Metadata = { title: "Service" }

type Props = { params: Promise<{ id: string }> }

export default function ServicePage({ params }: Props) {
  return (
    <Suspense
      fallback={<p className="text-muted-foreground">Loading service…</p>}
    >
      <Content params={params} />
    </Suspense>
  )
}

async function Content({ params }: Props) {
  const id = Number((await params).id)
  if (!Number.isSafeInteger(id)) notFound()
  const [result, logs, allocations, templates, nodes, databases] =
    await Promise.all([
      authedApi<ServiceDetails>(`/services/${id}`),
      authedApi<{ text: string }>(`/services/${id}/logs`),
      authedApi<Allocation[]>("/allocations"),
      authedApi<Template[]>("/templates"),
      authedApi<Node[]>("/nodes"),
      authedApi<Databases>(`/services/${id}/databases`),
    ])
  if (!result.ok) {
    if (result.status === 404) notFound()
    return <LoadError message={result.error} />
  }
  const service = result.data
  const { name, status } = service
  const template = templates.ok
    ? templates.data.find(({ id }) => id === service.template)
    : undefined
  const otherNodes = nodes.ok
    ? nodes.data.filter(({ id }) => id !== service.node_id)
    : []
  // What else is gone if its data is deleted.
  const lost = service.used_by.length
    ? `, including the databases of ${service.used_by.join(", ")}`
    : ""
  const isGame = template?.kind === "game"
  const isBehindProxy = service.settings.ONLINE_MODE === "FALSE"

  return (
    <>
      <AutoRefresh seconds={3} />
      <div className="mb-10 flex flex-wrap items-start justify-between gap-x-8 gap-y-5">
        <div className="min-w-0">
          <h1 className="wordmark text-4xl break-words">{name}</h1>
          <p className="mt-3 flex flex-wrap gap-x-5 gap-y-1">
            <ServiceStatus status={status} />
            <span className="break-all text-muted-foreground">
              {service.image}
            </span>
            {service.node && (
              <span className="text-muted-foreground">on {service.node}</span>
            )}
          </p>
          {service.domain && (
            <a
              href={`https://${service.domain}`}
              target="_blank"
              rel="noreferrer"
              className="mt-2 inline-block font-medium break-all underline underline-offset-4"
            >
              {service.domain}
            </a>
          )}
        </div>
        <div className="flex flex-wrap items-center gap-2">
          {(status === "stopped" || status === "failed") && (
            <ActionButton action={startService.bind(null, id)} label="Start" />
          )}
          {(status === "running" || status === "crashing") && (
            <>
              <ActionButton
                action={restartService.bind(null, id)}
                label="Restart"
              />
              <ActionButton action={stopService.bind(null, id)} label="Stop" />
            </>
          )}
          <RemoveButton
            name={name}
            action={removeService.bind(null, id)}
            label="Remove service"
            description={`This permanently deletes the service and all of its data${lost}.`}
          />
        </div>
      </div>

      {service.error && (
        <p
          role="alert"
          className="mb-10 border-l-4 border-destructive bg-muted p-4 break-words"
        >
          {service.error}
        </p>
      )}

      {status === "unknown" && (
        <p className="mb-10 border-l-4 border-destructive bg-muted p-4">
          The panel can&apos;t reach{" "}
          {service.node ? `the node ${service.node}` : "Docker on this server"},
          so it doesn&apos;t know if this service is running.
        </p>
      )}

      <div className="grid grid-cols-1 gap-12">
        <section>
          <h2 className="mb-4 text-xl font-bold">Terminal</h2>
          {status === "running" ? (
            <>
              {template?.console && (
                <p className="mb-4 text-muted-foreground">{template.console}</p>
              )}
              <Terminal id={id} name={name} />
            </>
          ) : (
            <p className="text-muted-foreground">
              Opens once the service is running.
            </p>
          )}
        </section>

        {service.source && (
          <Deployment
            id={id}
            source={service.source}
            // The page already shows it above if there's no version running.
            error={service.error ? null : service.source.error}
            building={status === "building"}
            suspended={status === "suspended"}
            checkError={service.check_error}
          />
        )}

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
                value={`${service.node_host ?? (await serverName())}:${service.public_port}`}
                secret={false}
              />
            )}
          </dl>
        </section>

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
                node={service.node_id}
                allocations={allocations.ok ? allocations.data : []}
              />
            </ActionForm>
          </section>
        )}

        {databases.ok &&
          (template?.kind !== "database" ||
            databases.data.databases.length > 0) && (
            <DatabaseList id={id} data={databases.data} />
          )}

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
            {template?.settings && (
              <GameFields
                settings={template.settings}
                values={service.settings}
              />
            )}
            <LimitFields
              memory={service.memory_mb}
              cpus={service.cpus}
              disk={service.disk_mb}
              diskUsed={service.disk_used}
            />
          </ActionForm>
        </section>

        <section>
          <h2 className="mb-4 text-xl font-bold">Logs</h2>
          {!logs.ok ? (
            <LoadError message={logs.error} />
          ) : logs.data.text ? (
            <Logs text={logs.data.text} />
          ) : (
            <p className="text-muted-foreground">Nothing logged yet.</p>
          )}
        </section>

        {otherNodes.length > 0 && status !== "moving" && (
          <section>
            <h2 className="text-xl font-bold">Move to another node</h2>
            <p className="mt-1 mb-6 max-w-xl text-muted-foreground">
              Stops the service, copies it with its data and starts it there.
              The old copy is only deleted once the new one runs. Services on
              different nodes can&apos;t reach each other by name.
              {service.domain &&
                " Point the domain to the new server afterwards."}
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
                  description={`This permanently deletes all of the service's data${lost}. Its settings and passwords stay.`}
                />
              </Manage>
            )}
          </dl>
        </section>
      </div>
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

function Deployment({
  id,
  source,
  error,
  building,
  suspended,
  checkError,
}: {
  id: number
  source: Source
  error: string | null
  building: boolean
  suspended: boolean
  checkError: string | null
}) {
  const url = `https://github.com/${source.repo}`

  return (
    <section>
      <div className="flex flex-wrap items-start justify-between gap-4">
        <div className="min-w-0">
          <h2 className="text-xl font-bold">Deployment</h2>
          <p className="mt-1 break-words text-muted-foreground">
            {source.commit ? (
              <>
                Version{" "}
                <a
                  href={`${url}/commit/${source.commit}`}
                  target="_blank"
                  rel="noreferrer"
                  className="font-medium text-foreground underline underline-offset-4"
                >
                  {source.commit.slice(0, 7)}
                </a>{" "}
                {source.message}
                {source.deployed_at && (
                  <>, deployed {formatDate(source.deployed_at)}</>
                )}
              </>
            ) : (
              "Nothing is deployed yet."
            )}
          </p>
        </div>
        {!building && !suspended && (
          <ActionButton
            action={deployService.bind(null, id)}
            label="Deploy now"
          />
        )}
      </div>
      {error && (
        <p
          role="alert"
          className="mt-5 border-l-4 border-destructive bg-muted p-4 break-words"
        >
          <span className="font-semibold">The last deploy failed.</span> {error}
        </p>
      )}
      {checkError && (
        <p className="mt-5 border-l-4 border-destructive bg-muted p-4 break-words">
          <span className="font-semibold">
            The panel can&apos;t look for new commits.
          </span>{" "}
          {checkError}
        </p>
      )}
      {source.log && (
        <details
          // Starts over when a build begins or ends, so that it opens and closes by itself.
          key={String(building)}
          open={building || !!source.error}
          className="mt-5"
        >
          <summary className="cursor-pointer font-medium">Build log</summary>
          <Logs text={source.log} label="Build log" />
        </details>
      )}
      <details className="mt-5">
        <summary className="cursor-pointer font-medium">
          Change repository or branch
        </summary>
        <ActionForm
          action={saveSource.bind(null, id)}
          submitLabel="Save and deploy"
          savedMessage="Saved"
          className="mt-5 max-w-md"
        >
          <SourceFields source={source} />
        </ActionForm>
      </details>
    </section>
  )
}
