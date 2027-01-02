import { getTranslate } from "@/lib/tolgee-server"
import { Suspense } from "react"

import { SettingsSearch } from "@/components/settings-search"
import { getSession } from "@/lib/session"

export default async function SettingsLayout({
  children,
}: {
  children: React.ReactNode
}) {
  const t = await getTranslate()

  return (
    <>
      <div className="mb-8 flex flex-wrap items-center justify-between gap-4">
        <h1 className="wordmark text-4xl">{t("Settings")}</h1>
        <Suspense>
          <Search />
        </Suspense>
      </div>
      <Suspense
        fallback={
          <p className="text-muted-foreground">{t("Loading settings…")}</p>
        }
      >
        {children}
      </Suspense>
    </>
  )
}

async function Search() {
  const session = await getSession()
  const user = session.ok && session.data.user
  return user && <SettingsSearch isAdmin={user.is_admin} />
}
