import Link from "next/link"
import { Suspense } from "react"

import { importEgg } from "@/app/actions"
import { EggDialog } from "@/components/egg-form"
import { LoadError } from "@/components/load-error"
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from "@/components/ui/table"
import type { Egg } from "@/lib/api"
import { byGroup } from "@/lib/groups"
import { authedApi } from "@/lib/session"
import { getTranslate, T, title } from "@/lib/tolgee-server"

export const generateMetadata = title("Eggs")

export default async function EggsPage() {
  const t = await getTranslate()

  return (
    <Suspense
      fallback={
        <>
          <h1 className="wordmark mb-8 text-4xl">{t("Eggs")}</h1>
          <p className="text-muted-foreground">{t("Loading eggs…")}</p>
        </>
      }
    >
      <Eggs />
    </Suspense>
  )
}

async function Eggs() {
  const t = await getTranslate()

  const eggs = await authedApi<Egg[]>("/eggs")
  if (!eggs.ok) return <LoadError message={eggs.error} />
  const groups = byGroup(eggs.data)

  return (
    <>
      <div className="mb-8 flex flex-wrap items-start justify-between gap-4">
        <div className="max-w-xl">
          <h1 className="wordmark text-4xl">{t("Eggs")}</h1>
          <p className="mt-3 text-muted-foreground">
            <T
              keyName={
                "An egg describes how to install and run a game. These come with the panel, and you can find more in <link>Pterodactyl's collection</link>. Those of Pelican work too."
              }
              params={{
                link: (
                  <a
                    href="https://github.com/pterodactyl/game-eggs"
                    target="_blank"
                    rel="noreferrer"
                    className="font-medium text-foreground underline underline-offset-4"
                  />
                ),
              }}
            />
          </p>
        </div>
        <EggDialog
          action={importEgg}
          groups={groups.flatMap(([group]) => group ?? [])}
        />
      </div>
      {groups.length === 0 && (
        <p className="border-t py-6 text-muted-foreground">
          {t("No eggs yet. Import one to add game servers from it.")}
        </p>
      )}
      {groups.length > 1 && (
        <nav
          aria-label={t("Groups")}
          className="mb-12 flex flex-wrap gap-x-6 gap-y-2"
        >
          {groups.map(([group, eggs], index) => (
            <a key={group} href={`#group-${index}`} className="font-medium">
              <span className="underline underline-offset-4">
                {group ?? t("Other")}
              </span>{" "}
              <span className="text-muted-foreground tabular-nums">
                {eggs.length}
              </span>
            </a>
          ))}
        </nav>
      )}
      {groups.map(([group, eggs], index) => (
        <section
          key={group}
          id={`group-${index}`}
          className="mb-14 scroll-mt-4"
        >
          <h2 className="mb-3 text-xl font-bold break-words">
            {group ?? t("Other")}
          </h2>
          <EggTable eggs={eggs} />
        </section>
      ))}
    </>
  )
}

async function EggTable({ eggs }: { eggs: Egg[] }) {
  const t = await getTranslate()

  return (
    <Table className="text-base sm:table-fixed">
      <TableHeader>
        <TableRow className="hover:bg-transparent">
          <TableHead className="pl-0">{t("Name")}</TableHead>
          <TableHead className="hidden w-80 md:table-cell">
            {t("Created by")}
          </TableHead>
          <TableHead className="w-24 pr-0 text-right">{t("Servers")}</TableHead>
        </TableRow>
      </TableHeader>
      <TableBody>
        {eggs.map((egg) => (
          <TableRow key={egg.id} className="hover:bg-transparent">
            <TableCell className="py-4 pl-0 align-top break-words whitespace-normal">
              <Link
                href={`/admin/eggs/${egg.id}`}
                className="font-semibold underline underline-offset-4"
              >
                {egg.name}
              </Link>
              <span className="mt-1 line-clamp-2 max-w-xl text-sm text-muted-foreground">
                {egg.description}
              </span>
              {egg.author && (
                <span className="mt-1 block text-sm break-all text-muted-foreground md:hidden">
                  {t("Created by {author}", { author: egg.author })}
                </span>
              )}
            </TableCell>
            <TableCell className="hidden py-4 align-top break-all whitespace-normal text-muted-foreground md:table-cell">
              {egg.author || t("Unknown")}
            </TableCell>
            <TableCell className="py-4 pr-0 text-right align-top tabular-nums">
              {egg.servers}
            </TableCell>
          </TableRow>
        ))}
      </TableBody>
    </Table>
  )
}
