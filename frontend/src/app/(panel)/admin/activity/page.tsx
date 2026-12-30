import type { Metadata } from "next"
import Link from "next/link"
import { Suspense } from "react"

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

export const metadata: Metadata = { title: "Activity" }

type Props = { searchParams: Promise<{ before?: string }> }

export default function ActivityPage({ searchParams }: Props) {
  return (
    <>
      <h1 className="wordmark mb-3 text-4xl">Activity</h1>
      <p className="mb-8 text-muted-foreground">
        What people did in this panel in the last 90 days.
      </p>
      <Suspense
        fallback={<p className="text-muted-foreground">Loading activity…</p>}
      >
        <Entries searchParams={searchParams} />
      </Suspense>
    </>
  )
}

async function Entries({ searchParams }: Props) {
  const before = Number((await searchParams).before)
  const query = Number.isSafeInteger(before) ? `?before=${before}` : ""
  const activity = await authedApi<Activity>(`/activity${query}`)
  if (!activity.ok) return <LoadError message={activity.error} />
  const { entries, has_more } = activity.data

  return (
    <>
      <Table className="text-base">
        <TableHeader>
          <TableRow className="hover:bg-transparent">
            <TableHead className="pl-0">Time</TableHead>
            <TableHead>Who</TableHead>
            <TableHead className="pr-0">What</TableHead>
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
                  <span className="text-muted-foreground">The panel</span>
                )}
              </TableCell>
              <TableCell className="pr-0 whitespace-normal wrap-anywhere">
                {action} <span className="font-semibold">{target}</span>
              </TableCell>
            </TableRow>
          ))}
        </TableBody>
      </Table>
      <nav aria-label="Pages" className="mt-6 flex gap-6 font-medium">
        {query && (
          <Link href="/admin/activity" className="underline underline-offset-4">
            Newest
          </Link>
        )}
        {has_more && (
          <Link
            href={`/admin/activity?before=${entries[entries.length - 1].id}`}
            className="underline underline-offset-4"
          >
            Older
          </Link>
        )}
      </nav>
    </>
  )
}
