"use client"

import { useState, useTransition } from "react"

import { Button } from "@/components/ui/button"

export function RoleButton({
  name,
  action,
  label,
}: {
  name: string
  action: () => Promise<{ error?: string }>
  label: string
}) {
  const [error, setError] = useState<string>()
  const [pending, startTransition] = useTransition()

  return (
    <>
      {error && (
        <span
          role="alert"
          className="text-sm whitespace-normal text-destructive"
        >
          {error}
        </span>
      )}
      <Button
        variant="outline"
        disabled={pending}
        aria-label={`${label}: ${name}`}
        onClick={() =>
          startTransition(async () => setError((await action()).error))
        }
      >
        {label}
      </Button>
    </>
  )
}
