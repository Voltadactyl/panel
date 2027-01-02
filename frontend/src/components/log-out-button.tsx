"use client"

import { useTranslate } from "@tolgee/react"
import { logOut } from "@/app/actions"

/** Loads the login page from scratch, so no earlier pages stay in memory. */
export async function leave() {
  await logOut()
  // eslint-disable-next-line @next/next/no-location-assign-relative-destination -- a full load is the point
  window.location.assign("/login")
}

export function LogOutButton({ className }: { className?: string }) {
  const { t } = useTranslate()

  return (
    <form action={leave}>
      <button className={className}>{t("Log out")}</button>
    </form>
  )
}
