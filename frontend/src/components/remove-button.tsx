"use client"

import { Trash2 } from "lucide-react"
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
import { Button } from "@/components/ui/button"

/** A button that asks before it does something that can't be undone. */
export function RemoveButton({
  name,
  action,
  label,
  description,
  verb = "Remove",
}: {
  name: string
  action: () => Promise<FormState>
  label: string
  description: string
  /** Anything else than removing gets a button with text instead of a bin. */
  verb?: "Remove" | "Reinstall"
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
          verb === "Remove" ? (
            <Button variant="ghost" size="icon" aria-label={`Remove ${name}`} />
          ) : (
            <Button variant="outline" />
          )
        }
      >
        {verb === "Remove" ? <Trash2 /> : verb}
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
            variant="destructive"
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
