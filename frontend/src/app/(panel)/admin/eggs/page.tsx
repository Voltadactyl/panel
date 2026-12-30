import type { Metadata } from "next"
import { Suspense } from "react"

import { importEgg, removeEgg } from "@/app/actions"
import { EggForm } from "@/components/egg-form"
import { LoadError } from "@/components/load-error"
import { RemoveButton } from "@/components/remove-button"
import type { Egg } from "@/lib/api"
import { authedApi } from "@/lib/session"

export const metadata: Metadata = { title: "Eggs" }

export default function EggsPage() {
  return (
    <>
      <h1 className="wordmark mb-3 text-4xl">Eggs</h1>
      <p className="mb-8 max-w-xl text-muted-foreground">
        Pterodactyl and Pelican describe each game in a file called an egg. An
        egg you import here shows up under Add game server.
      </p>
      <Suspense
        fallback={<p className="text-muted-foreground">Loading eggs…</p>}
      >
        <Eggs />
      </Suspense>
    </>
  )
}

async function Eggs() {
  const eggs = await authedApi<Egg[]>("/eggs")
  if (!eggs.ok) return <LoadError message={eggs.error} />

  return (
    <>
      {eggs.data.length > 0 && (
        <ul className="mb-12 border-t">
          {eggs.data.map(({ id, name, description, unsupported }) => (
            <li
              key={id}
              className="flex items-center justify-between gap-6 border-b py-3"
            >
              <div className="min-w-0">
                <p className="font-semibold break-words">{name}</p>
                <p className="line-clamp-2 max-w-2xl text-sm break-words text-muted-foreground">
                  {description}
                </p>
                {unsupported.length > 0 && (
                  <p className="mt-1 text-sm break-words">
                    The panel can&apos;t set the port in{" "}
                    {unsupported.join(", ")} for you. If the game ignores its
                    public port, change it there.
                  </p>
                )}
              </div>
              <RemoveButton
                name={name}
                action={removeEgg.bind(null, id)}
                label="Remove egg"
                description="You can't add new servers from it anymore. The ones you have keep working."
              />
            </li>
          ))}
        </ul>
      )}
      <h2 className="text-xl font-bold">Import an egg</h2>
      <p className="mt-1 mb-6 max-w-xl text-muted-foreground">
        Find them in{" "}
        <a
          href="https://github.com/pterodactyl/game-eggs"
          target="_blank"
          rel="noreferrer"
          className="font-medium text-foreground underline underline-offset-4"
        >
          Pterodactyl&apos;s collection
        </a>
        . An egg runs its own script and Docker image on your server, so only
        import ones you trust.
      </p>
      <EggForm action={importEgg} />
    </>
  )
}
