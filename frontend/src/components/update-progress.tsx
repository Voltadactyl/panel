"use client"

import { useTranslate } from "@tolgee/react"
import { useEffect, useState } from "react"

/** Waits until the panel is back, as its new version or as the one that was here before. */
export function UpdateProgress({ to }: { to: string }) {
  const { t } = useTranslate()

  const [isAway, setIsAway] = useState(false)

  useEffect(() => {
    let isOpen = true
    async function look() {
      while (isOpen) {
        await new Promise((done) => setTimeout(done, 2000))
        const signal = AbortSignal.timeout(5000)
        const response = await fetch("/update", { signal }).catch(() => null)
        const status = response?.ok
          ? await response.json().catch(() => null)
          : null
        if (!isOpen) return
        if (status && !status.is_updating) return location.reload()
        setIsAway(!status)
      }
    }
    look()
    return () => {
      isOpen = false
    }
  }, [])

  return (
    <div role="status" className="max-w-xl bg-muted px-6 py-5">
      <p className="font-bold">
        {isAway
          ? t("Restarting the panel…")
          : t("Downloading version {to}…", { to })}
      </p>
      <p className="mt-1 text-muted-foreground">
        {t(
          "This can take a few minutes. The page comes back by itself, and your services keep running."
        )}
      </p>
    </div>
  )
}
