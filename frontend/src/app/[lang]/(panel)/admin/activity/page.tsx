import { getTranslate, title } from "@/lib/tolgee-server"
import { Suspense } from "react"

import { ActivityList } from "@/components/activity-list"

export const generateMetadata = title("Activity")

type Props = { searchParams: Promise<{ before?: string }> }

export default async function ActivityPage({ searchParams }: Props) {
  const t = await getTranslate()

  return (
    <>
      <h1 className="wordmark mb-3 text-4xl">{t("Activity")}</h1>
      <p className="mb-8 text-muted-foreground">
        {t("What people did in this panel in the last 90 days.")}
      </p>
      <Suspense
        fallback={
          <p className="text-muted-foreground">{t("Loading activity…")}</p>
        }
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
