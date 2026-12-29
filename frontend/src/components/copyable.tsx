"use client"

import { useState } from "react"

import { Button } from "@/components/ui/button"

/** A value to use elsewhere. Secrets stay hidden until you ask for them. */
export function Copyable({
  label,
  value,
  secret,
}: {
  label: string
  value: string
  secret: boolean
}) {
  const [shown, setShown] = useState(!secret)
  const [copied, setCopied] = useState(false)

  async function copy() {
    try {
      await navigator.clipboard.writeText(value)
      setCopied(true)
      setTimeout(() => setCopied(false), 2000)
    } catch {
      // Browsers only allow copying over HTTPS, so show it to copy by hand.
      setShown(true)
    }
  }

  return (
    <div className="flex items-center gap-3 border-b py-2.5">
      <div className="min-w-0 flex-1 sm:flex sm:items-baseline">
        <dt className="shrink-0 text-sm text-muted-foreground sm:w-36">
          {label}
        </dt>
        <dd className="font-medium break-all">
          {shown ? value : <span aria-label="Hidden">••••••••••••</span>}
        </dd>
      </div>
      {secret && (
        <Button
          variant="ghost"
          aria-label={`${shown ? "Hide" : "Show"} ${label}`}
          onClick={() => setShown(!shown)}
        >
          {shown ? "Hide" : "Show"}
        </Button>
      )}
      <Button variant="ghost" aria-label={`Copy ${label}`} onClick={copy}>
        <span aria-live="polite">{copied ? "Copied" : "Copy"}</span>
      </Button>
    </div>
  )
}
