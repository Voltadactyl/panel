"use client"

import { useTranslate } from "@tolgee/react"
import { useState } from "react"

import { Button } from "@/components/ui/button"

/** A command to run elsewhere, with a button to copy it. */
export function Command({ label, text }: { label: string; text: string }) {
  const { t } = useTranslate()

  const [copied, setCopied] = useState<boolean>()

  async function copy() {
    try {
      await navigator.clipboard.writeText(text)
      setCopied(true)
      setTimeout(() => setCopied(undefined), 2000)
    } catch {
      setCopied(false)
    }
  }

  return (
    <div className="rounded-md bg-ink p-4 text-bone">
      <code className="block text-sm leading-relaxed break-all whitespace-pre-wrap select-all">
        {text}
      </code>
      <div className="mt-3 flex items-center gap-4">
        <Button
          aria-label={t("Copy the command to {label}", { label })}
          onClick={copy}
        >
          {copied ? t("Copied") : t("Copy")}
        </Button>
        <p role="status" className="text-sm">
          {copied === false &&
            t(
              "Your browser only allows copying over HTTPS. Select the text instead."
            )}
        </p>
      </div>
    </div>
  )
}
