"use client"

import { Delete02Icon } from "@hugeicons/core-free-icons"
import { useState, useTransition } from "react"

import type { FormState } from "@/app/actions"
import {
  AlertDialog,
  AlertDialogAction,
  AlertDialogCancel,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogTitle,
  AlertDialogTrigger,
} from "@/components/ui/alert-dialog"
import { Icon } from "@/components/icon"
import { Button } from "@/components/ui/button"

/** A button that asks before it does something that can't be undone. */
export function RemoveButton({
  name,
  action,
  label,
  description,
  verb = "Remove",
  asText = verb !== "Remove",
  isDestructive = true,
  disabled,
}: {
  name: string
  action: () => Promise<FormState>
  label: string
  description: string
  verb?: "Remove" | "Reinstall" | "Restore" | "Install"
  /** Shows the verb instead of only a bin. */
  asText?: boolean
  isDestructive?: boolean
  disabled?: boolean
}) {
  const [open, setOpen] = useState(false)
  const [error, setError] = useState<string>()
  const [pending, startTransition] = useTransition()

  function remove() {
    startTransition(async () => {
      const result = await action()
      setError(result.error)
      if (!result.error) setOpen(false)
    })
  }

  return (
    <AlertDialog
      open={open}
      onOpenChange={(next) => {
        setOpen(next)
        setError(undefined)
      }}
    >
      <AlertDialogTrigger
        render={
          asText ? (
            <Button
              variant={isDestructive ? "destructive" : "outline"}
              aria-label={`${verb} ${name}`}
              disabled={disabled}
            />
          ) : (
            <Button
              variant="ghost"
              size="icon"
              aria-label={`Remove ${name}`}
              disabled={disabled}
            />
          )
        }
      >
        {asText ? verb : <Icon icon={Delete02Icon} />}
      </AlertDialogTrigger>
      <AlertDialogContent>
        <AlertDialogHeader>
          <AlertDialogTitle>
            {verb} {name}?
          </AlertDialogTitle>
          <AlertDialogDescription>{description}</AlertDialogDescription>
        </AlertDialogHeader>
        {error && (
          <p role="alert" className="text-sm text-destructive">
            {error}
          </p>
        )}
        <AlertDialogFooter>
          <AlertDialogCancel>Cancel</AlertDialogCancel>
          <AlertDialogAction
            variant={isDestructive ? "destructive" : "default"}
            onClick={remove}
            disabled={pending}
          >
            {pending ? `${verb.replace(/e$/, "")}ing…` : label}
          </AlertDialogAction>
        </AlertDialogFooter>
      </AlertDialogContent>
    </AlertDialog>
  )
}
