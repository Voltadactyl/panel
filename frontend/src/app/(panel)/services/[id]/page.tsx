import type { Metadata } from "next"
import { Suspense } from "react"

import { deployService, saveSource } from "@/app/actions"
import { ActionButton } from "@/components/action-button"
import { ActionForm } from "@/components/action-form"
import { Console } from "@/components/console"
import { Logs } from "@/components/logs"
import { SourceFields } from "@/components/settings-fields"
import { Terminal } from "@/components/terminal"
import type { Source, Template } from "@/lib/api"
import { formatDate } from "@/lib/format"
import { getService, type ServiceProps } from "@/lib/service"
import { authedApi } from "@/lib/session"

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
  const { id, name, status } = service
  const templates = await authedApi<Template[]>("/templates")
  const template = templates.ok
    ? templates.data.find(({ id }) => id === service.template)
    : undefined
  const isGame = template?.kind === "game"

  return (
    <>
      <section>
        <h2 className="mb-4 text-xl font-bold">Console</h2>
        <Console
          // A game that isn't running can't take commands.
          takesCommands={isGame && status === "running"}
          id={id}
          name={name}
        />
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
        <h2 className="mb-4 text-xl font-bold">Terminal</h2>
        {status === "running" ? (
          <Terminal id={id} name={name} />
        ) : (
          <p className="text-muted-foreground">
            Opens once the service is running.
          </p>
        )}
      </section>
    </>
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
