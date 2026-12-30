import type { Metadata } from "next"
import { Suspense } from "react"

import { deployService, rollBack, saveCompose, saveSource } from "@/app/actions"
import { NoAccess } from "@/components/no-access"
import { ActionButton } from "@/components/action-button"
import { ActionForm } from "@/components/action-form"
import { Console } from "@/components/console"
import { Logs } from "@/components/logs"
import { ComposeFields, SourceFields } from "@/components/settings-fields"
import type { Deploy, ServiceDetails, Source, Stack } from "@/lib/api"
import { formatDate } from "@/lib/format"
import { getService, may, type ServiceProps } from "@/lib/service"

export const metadata: Metadata = { title: "Console" }

export default function Page({ params }: ServiceProps) {
  return (
    <Suspense fallback={<p className="text-muted-foreground">Loading…</p>}>
      <ServiceConsole params={params} />
    </Suspense>
  )
}

async function ServiceConsole({ params }: ServiceProps) {
  const result = await getService(params)
  if (!result.ok) return null
  const service = result.data
  if (!may(service, "console")) return <NoAccess />
  const { id, name, status } = service
  // It only helps until the game has run.
  const hasFailed = ["failed", "crashing", "stopped"].includes(status)
  const isInstalling = ["installing", "reinstalling"].includes(status)

  return (
    <>
      {service.install_log !== null && (isInstalling || hasFailed) && (
        <details
          // Starts over when the install begins or ends, so that it opens and closes by itself.
          key={String(isInstalling)}
          open={isInstalling || status === "failed"}
        >
          <summary className="cursor-pointer font-medium">Install log</summary>
          <Logs
            text={service.install_log || "Getting ready…"}
            label="Install log"
          />
        </details>
      )}

      <section>
        <h2 className="mb-4 text-xl font-bold">Console</h2>
        <Console
          parts={service.stack?.parts}
          isGame={service.kind === "game"}
          isRunning={status === "running"}
          canOpenShell={!service.wings}
          id={id}
          name={name}
        />
      </section>

      {service.stack && (
        <Containers
          service={service}
          stack={service.stack}
          isAdmin={may(service, "admin")}
        />
      )}

      {service.source && (
        <Deployment
          id={id}
          deploys={service.deploys}
          source={service.source}
          // The page already shows it above if there's no version running.
          error={service.error ? null : service.source.error}
          building={status === "building"}
          isBusy={
            !["running", "stopped", "crashing", "failed"].includes(status)
          }
          checkError={service.check_error}
        />
      )}
    </>
  )
}

const PART_STATES: Record<string, string> = {
  running: "Running",
  restarting: "Keeps crashing",
  exited: "Stopped",
  created: "Stopped",
  paused: "Paused",
  missing: "Not made yet",
}

/** The containers of a Compose file, and the file itself. */
function Containers({
  service: { id, status, port, error },
  stack,
  isAdmin,
}: {
  service: ServiceDetails
  stack: Stack
  isAdmin: boolean
}) {
  const isStarting = status === "starting"
  const isIdle = ["running", "stopped", "crashing", "failed"].includes(status)

  return (
    <section>
      <div className="flex flex-wrap items-start justify-between gap-4">
        <h2 className="text-xl font-bold">Containers</h2>
        {isAdmin && isIdle && (
          <ActionButton
            action={deployService.bind(null, id)}
            label="Update images"
          />
        )}
      </div>
      <ul className="mt-4 border-t">
        {stack.parts.map(({ name, state }, index) => (
          <li
            key={`${name} ${index}`}
            className="flex flex-wrap items-center justify-between gap-x-4 border-b py-3"
          >
            <span className="font-medium break-all">
              {name}
              {name === stack.main && stack.parts.length > 1 && (
                <span className="font-normal text-muted-foreground">
                  {" "}
                  (main)
                </span>
              )}
            </span>
            <span className="text-muted-foreground">
              {PART_STATES[state] ?? state}
            </span>
          </li>
        ))}
      </ul>
      {stack.error && !error && (
        <p
          role="alert"
          className="mt-5 border-l-4 border-destructive bg-muted p-4 break-words"
        >
          <span className="font-semibold">The last start failed.</span>{" "}
          {stack.error}
        </p>
      )}
      {stack.log && (
        <details
          // Starts over when it begins or ends, so that it opens and closes by itself.
          key={String(isStarting)}
          open={isStarting || !!stack.error}
          className="mt-5"
        >
          <summary className="cursor-pointer font-medium">Start log</summary>
          <Logs text={stack.log} label="Start log" />
        </details>
      )}
      {isAdmin && (
        <details className="mt-5">
          <summary className="cursor-pointer font-medium">
            Change the Compose file
          </summary>
          <ActionForm
            action={saveCompose.bind(null, id)}
            submitLabel="Save and restart"
            savedMessage="Saved"
            className="mt-5 max-w-2xl"
          >
            <ComposeFields stack={{ ...stack, port }} />
          </ActionForm>
        </details>
      )}
    </section>
  )
}

/** The versions that are still on the node. */
function Versions({
  id,
  deploys,
  isBusy,
}: {
  id: number
  deploys: Deploy[]
  isBusy: boolean
}) {
  return (
    <div className="mt-8">
      <h3 className="font-semibold">Versions</h3>
      <p className="mt-1 mb-4 max-w-xl text-sm text-muted-foreground">
        Going back only changes the code, not your data or settings. The next
        push still gets deployed if you turned that on.
      </p>
      <ul className="border-t">
        {deploys.map((deploy) => (
          <li
            key={deploy.id}
            className="flex flex-wrap items-center justify-between gap-x-4 gap-y-2 border-b py-3"
          >
            <div className="min-w-0">
              <p className="break-words">
                <a
                  href={`https://github.com/${deploy.repo}/commit/${deploy.commit}`}
                  target="_blank"
                  rel="noreferrer"
                  className="font-medium underline underline-offset-4"
                >
                  {deploy.commit.slice(0, 7)}
                </a>{" "}
                {deploy.message}
              </p>
              <p className="text-sm text-muted-foreground">
                Built {formatDate(deploy.created_at)}
              </p>
            </div>
            {deploy.is_current ? (
              <span className="text-sm font-medium">Runs now</span>
            ) : (
              !isBusy && (
                <ActionButton
                  action={rollBack.bind(null, id, deploy.id)}
                  label="Go back to this"
                  name={deploy.commit.slice(0, 7)}
                />
              )
            )}
          </li>
        ))}
      </ul>
    </div>
  )
}

function Deployment({
  id,
  deploys,
  source,
  error,
  building,
  isBusy,
  checkError,
}: {
  id: number
  deploys: Deploy[]
  source: Source
  error: string | null
  building: boolean
  isBusy: boolean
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
                {source.recipe && <>. Built as {source.recipe}</>}
              </>
            ) : (
              "Nothing is deployed yet."
            )}
          </p>
        </div>
        {!isBusy && (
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
      {deploys.length > 1 && (
        <Versions id={id} deploys={deploys} isBusy={isBusy} />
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
