import { getTranslate } from "@/lib/tolgee-server"
import Link from "next/link"

import { LoadError } from "@/components/load-error"
import { LocalTime } from "@/components/local-time"
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from "@/components/ui/table"
import type { Activity } from "@/lib/api"
import { authedApi } from "@/lib/session"

/** One page of what people did, with links to the others. */
export async function ActivityList({
  source,
  page,
  searchParams,
}: {
  /** Where the backend has the entries. */
  source: string
  /** The page this is on. */
  page: string
  searchParams: Promise<{ before?: string }>
}) {
  const t = await getTranslate()

  const before = Number((await searchParams).before)
  const query = Number.isSafeInteger(before) ? `?before=${before}` : ""
  const activity = await authedApi<Activity>(`${source}${query}`)
  if (!activity.ok) return <LoadError message={activity.error} />
  const { entries, has_more } = activity.data
  if (!entries.length) {
    return <p className="text-muted-foreground">{t("Nothing yet.")}</p>
  }

  return (
    <>
      <Table className="text-base">
        <TableHeader>
          <TableRow className="hover:bg-transparent">
            <TableHead className="pl-0">{t("Time")}</TableHead>
            <TableHead>{t("Who")}</TableHead>
            <TableHead className="pr-0">{t("What")}</TableHead>
          </TableRow>
        </TableHeader>
        <TableBody>
          {entries.map(({ id, at, username, action, target }) => (
            <TableRow key={id} className="align-top hover:bg-transparent">
              <TableCell className="pl-0 text-muted-foreground">
                <LocalTime at={at} />
              </TableCell>
              <TableCell className="whitespace-normal break-words">
                {username ?? (
                  <span className="text-muted-foreground">
                    {t("The panel")}
                  </span>
                )}
              </TableCell>
              <TableCell className="pr-0 whitespace-normal wrap-anywhere">
                {action} <span className="font-semibold">{target}</span>
              </TableCell>
            </TableRow>
          ))}
        </TableBody>
      </Table>
      <nav aria-label={t("Pages")} className="mt-6 flex gap-6 font-medium">
        {query && (
          <Link href={page} className="underline underline-offset-4">
            {t("Newest")}
          </Link>
        )}
        {has_more && (
          <Link
            href={`${page}?before=${entries[entries.length - 1].id}`}
            className="underline underline-offset-4"
          >
            {t("Older")}
          </Link>
        )}
      </nav>
    </>
  )
}
