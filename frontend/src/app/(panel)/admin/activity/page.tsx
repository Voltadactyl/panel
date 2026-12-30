import type { Metadata } from "next"
import { Suspense } from "react"

import { ActivityList } from "@/components/activity-list"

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
        <ActivityList
          source="/activity"
          page="/admin/activity"
          searchParams={searchParams}
        />
      </Suspense>
    </>
  )
}
