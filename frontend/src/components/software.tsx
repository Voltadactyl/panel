"use client"

import { PackageIcon } from "@hugeicons/core-free-icons"
import { useEffect, useState, useTransition } from "react"

import {
  installAddon,
  installModpack,
  removeAddon,
  saveSoftware,
  searchAddons,
} from "@/app/actions"
import { ActionButton } from "@/components/action-button"
import { ActionForm, Field, SelectField } from "@/components/action-form"
import { Icon } from "@/components/icon"
import { RemoveButton } from "@/components/remove-button"
import { Button } from "@/components/ui/button"
import { Input } from "@/components/ui/input"
import type { Addons, AddonSource, Software as Data } from "@/lib/api"
import { formatBytes } from "@/lib/format"

const SOURCES: Record<AddonSource, string> = {
  modrinth: "Modrinth",
  hangar: "Hangar",
  spigot: "SpigotMC",
}

/** What a Minecraft server runs, and what to add to it. */
export function Software({ id, software }: { id: number; software: Data }) {
  const { current, kind, modpack, installed, problem } = software
  const type = current?.types
    .find(([value]) => value === current.type)?.[1]
    // Leaves out what it's for.
    .split(",")[0]

  return (
    <>
      {current && (
        <section>
          <h2 className="text-xl font-bold">Server software</h2>
          <p className="mt-1 mb-6 max-w-xl text-muted-foreground">
            {modpack
              ? `Runs the modpack ${modpack}. Saving something else here stops using it.`
              : `Runs ${type ?? current.type}${software.game_version ? ` on Minecraft ${software.game_version}` : ""}.`}{" "}
            Back up first, because an older version can&apos;t open a newer
            world.
          </p>
          <ActionForm
            key={current.type + current.version}
            action={saveSoftware.bind(null, id)}
            submitLabel="Save and restart"
            savedMessage="Saved"
            className="max-w-md"
          >
            <SelectField
              label="Server type"
              name="type"
              defaultValue={current.type}
            >
              {current.types.map(([value, label]) => (
                <option key={value} value={value}>
                  {label}
                </option>
              ))}
            </SelectField>
            <Field
              label="Minecraft version"
              name="version"
              required
              maxLength={60}
              autoComplete="off"
              defaultValue={current.version}
              hint="LATEST, or a version such as 1.21.4"
            />
          </ActionForm>
        </section>
      )}

      {kind && (
        <section>
          <h2 className="text-xl font-bold">
            {kind === "plugin" ? "Plugins" : "Mods"}
          </h2>
          <p className="mt-1 mb-4 text-muted-foreground">
            Restart the server after a change.
          </p>
          {problem ? (
            <p className="border-l-4 border-destructive bg-muted p-4 break-words">
              {problem}
            </p>
          ) : installed.length === 0 ? (
            <p className="text-muted-foreground">Nothing installed yet.</p>
          ) : (
            <ul className="border-t">
              {installed.map(
                ({ file, size, name, version, source, project }) => (
                  <li
                    key={file}
                    className="flex items-center justify-between gap-4 border-b py-3"
                  >
                    <div className="min-w-0">
                      <p className="font-semibold wrap-anywhere">
                        {name ?? file}
                      </p>
                      <p className="text-sm wrap-anywhere text-muted-foreground">
                        {source && source !== "spigot" && `${version}, `}
                        {formatBytes(size)}
                        {source && `, from ${SOURCES[source]}`}
                      </p>
                    </div>
                    <div className="flex shrink-0 items-center gap-1">
                      {source && project && (
                        <ActionButton
                          action={installAddon.bind(null, id, source, project)}
                          label="Update"
                          name={name}
                          savedMessage="Newest"
                        />
                      )}
                      <RemoveButton
                        name={name ?? file}
                        action={removeAddon.bind(null, id, file)}
                        label={`Remove ${kind}`}
                        description="This deletes its file. Its settings stay."
                      />
                    </div>
                  </li>
                )
              )}
            </ul>
          )}
        </section>
      )}

      {kind && (
        <Browser
          key={kind}
          title={kind === "plugin" ? "Add plugins" : "Add mods"}
          description={
            kind === "plugin"
              ? "Installs the newest version for this server, with everything it needs."
              : "Installs the newest version for this server, with everything it needs. Players often need the same mods."
          }
          id={id}
          sources={software.sources}
          installed={installed.map(({ project }) => project)}
        />
      )}
      {current && (
        <Browser
          title="Modpacks"
          description="A modpack brings its own mods, server type and Minecraft version. Players need the same pack."
          id={id}
          sources={["modrinth"]}
          modpacks
        />
      )}
    </>
  )
}

function Browser({
  title,
  description,
  id,
  sources,
  installed = [],
  modpacks = false,
}: {
  title: string
  description: string
  id: number
  sources: AddonSource[]
  installed?: (string | undefined)[]
  modpacks?: boolean
}) {
  const [source, setSource] = useState(sources[0])
  const [query, setQuery] = useState("")
  const [page, setPage] = useState(0)
  const [found, setFound] = useState<Addons>()
  const [error, setError] = useState<string>()
  const [pending, startSearch] = useTransition()

  useEffect(() => {
    let isOld = false
    const timer = setTimeout(
      () =>
        startSearch(async () => {
          const search = { source, query, page, modpacks }
          const result = await searchAddons(id, search)
          if (isOld) return
          setError(result.ok ? undefined : result.error)
          if (!result.ok) return
          setFound((earlier) => ({
            ...result.data,
            results: [
              ...(page > 0 && earlier ? earlier.results : []),
              ...result.data.results,
            ],
          }))
        }),
      // Waits until someone stops typing.
      page > 0 ? 0 : 400
    )
    return () => {
      isOld = true
      clearTimeout(timer)
    }
  }, [id, source, query, page, modpacks])

  return (
    <section>
      <h2 className="text-xl font-bold">{title}</h2>
      <p className="mt-1 mb-4 max-w-xl text-muted-foreground">{description}</p>
      <div className="mb-4 flex flex-wrap gap-2">
        <Input
          type="search"
          aria-label={`Search ${modpacks ? "modpacks" : "on this website"}`}
          placeholder="Search"
          value={query}
          maxLength={100}
          onChange={({ target }) => {
            setQuery(target.value)
            setPage(0)
          }}
          className="max-w-sm"
        />
        {sources.length > 1 && (
          <select
            aria-label="Website"
            value={source}
            onChange={({ target }) => {
              setSource(target.value as AddonSource)
              setPage(0)
            }}
            className="h-8 rounded-lg border border-input bg-background px-2 text-base outline-none focus-visible:border-ring focus-visible:ring-3 focus-visible:ring-ring/50 md:text-sm"
          >
            {sources.map((source) => (
              <option key={source} value={source}>
                {SOURCES[source]}
              </option>
            ))}
          </select>
        )}
      </div>
      {error && (
        <p role="alert" className="mb-4 text-destructive">
          {error}
        </p>
      )}
      <ul className={pending ? "border-t opacity-60" : "border-t"}>
        {found?.results.map((addon) => (
          <li
            key={addon.project}
            className="flex items-center gap-4 border-b py-3"
          >
            {addon.icon ? (
              // eslint-disable-next-line @next/next/no-img-element -- from another website, which already made it small
              <img
                src={addon.icon}
                alt=""
                width={48}
                height={48}
                loading="lazy"
                referrerPolicy="no-referrer"
                className="size-12 shrink-0 rounded-md bg-muted object-cover"
              />
            ) : (
              <span className="flex size-12 shrink-0 items-center justify-center rounded-md bg-muted text-muted-foreground">
                <Icon icon={PackageIcon} className="size-6" />
              </span>
            )}
            <div className="min-w-0 flex-1">
              <a
                href={addon.url}
                target="_blank"
                rel="noreferrer"
                className="font-semibold wrap-anywhere hover:underline"
              >
                {addon.name}
              </a>
              <p className="line-clamp-2 text-sm wrap-anywhere text-muted-foreground">
                {addon.description}
              </p>
              <p className="text-sm text-muted-foreground">
                {addon.downloads.toLocaleString("en")} downloads
                {addon.author && `, by ${addon.author}`}
              </p>
            </div>
            <div className="max-w-40 shrink-0">
              {addon.external ? (
                <span className="text-sm text-muted-foreground">
                  Only on its website
                </span>
              ) : modpacks ? (
                <RemoveButton
                  verb="Install"
                  isDestructive={false}
                  name={addon.name}
                  action={installModpack.bind(null, id, addon.project)}
                  label="Install and restart"
                  description="This changes the server type and Minecraft version, and the world may not work with it. Back up first, or use a new server."
                />
              ) : installed.includes(addon.project) ? (
                <span className="text-sm text-muted-foreground">Installed</span>
              ) : (
                <ActionButton
                  action={installAddon.bind(null, id, source, addon.project)}
                  label="Install"
                  name={addon.name}
                />
              )}
            </div>
          </li>
        ))}
      </ul>
      {!found && !error && <p className="py-4">Searching…</p>}
      {found?.results.length === 0 && !pending && (
        <p className="py-4 text-muted-foreground">Nothing found.</p>
      )}
      {found?.has_more && (
        <Button
          variant="outline"
          disabled={pending}
          onClick={() => setPage(page + 1)}
          className="mt-4"
        >
          Show more
        </Button>
      )}
    </section>
  )
}
