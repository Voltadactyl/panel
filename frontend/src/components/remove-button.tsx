"use client"

import { message } from "@/lib/i18n"
import { useTranslate } from "@tolgee/react"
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

/** What the button says, its name for screen readers, and the question. */
const VERBS = {
  Remove: [
    message("Remove"),
    message("Remove {name}"),
    message("Remove {name}?"),
  ],
  Reinstall: [
    message("Reinstall"),
    message("Reinstall {name}"),
    message("Reinstall {name}?"),
  ],
  Restore: [
    message("Restore"),
    message("Restore {name}"),
    message("Restore {name}?"),
  ],
  Install: [
    message("Install"),
    message("Install {name}"),
    message("Install {name}?"),
  ],
}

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
  verb?: keyof typeof VERBS
  /** Shows the verb instead of only a bin. */
  asText?: boolean
  isDestructive?: boolean
  disabled?: boolean
}) {
  const { t } = useTranslate()
  const [short, labelled, question] = VERBS[verb]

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
              aria-label={t(labelled, { name })}
              disabled={disabled}
            />
          ) : (
            <Button
              variant="ghost"
              size="icon"
              aria-label={t(labelled, { name })}
              disabled={disabled}
            />
          )
        }
      >
        {asText ? t(short) : <Icon icon={Delete02Icon} />}
      </AlertDialogTrigger>
      <AlertDialogContent>
        <AlertDialogHeader>
          <AlertDialogTitle>{t(question, { name })}</AlertDialogTitle>
          <AlertDialogDescription>{description}</AlertDialogDescription>
        </AlertDialogHeader>
        {error && (
          <p role="alert" className="text-sm text-destructive">
            {error}
          </p>
        )}
        <AlertDialogFooter>
          <AlertDialogCancel>{t("Cancel")}</AlertDialogCancel>
          <AlertDialogAction
            variant={isDestructive ? "destructive" : "default"}
            onClick={remove}
            disabled={pending}
          >
            {pending ? t("One moment…") : label}
          </AlertDialogAction>
        </AlertDialogFooter>
      </AlertDialogContent>
    </AlertDialog>
  )
}
