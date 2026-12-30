"use client"

import type { IconSvgElement } from "@hugeicons/react"
import { useState, useTransition } from "react"

import type { FormState } from "@/app/actions"
import { Icon } from "@/components/icon"
import { Button } from "@/components/ui/button"

/** A button that runs a server action and shows its error or a success message. */
export function ActionButton({
  action,
  label,
  icon,
  name,
  savedMessage,
}: {
  action: () => Promise<FormState>
  label: string
  icon?: IconSvgElement
  /** What the button applies to, for screen readers. */
  name?: string
  savedMessage?: string
}) {
  const [state, setState] = useState<FormState>({})
  const [pending, startTransition] = useTransition()

  return (
    <div className="flex flex-wrap items-center gap-x-4 gap-y-2">
      <Button
        variant="outline"
        disabled={pending}
        aria-label={name && `${label}: ${name}`}
        onClick={() =>
          startTransition(async () => {
            const next = await action()
            setState(next)
          })
        }
      >
        {icon && <Icon icon={icon} />}
        {label}
      </Button>
      {state.error && (
        <span
          role="alert"
          className="text-sm whitespace-normal text-destructive"
        >
          {state.error}
        </span>
      )}
      {savedMessage && (
        <span role="status" className="text-sm text-muted-foreground">
          {state.saved && !pending && savedMessage}
        </span>
      )}
    </div>
  )
}
