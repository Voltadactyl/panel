"use client"

import { useTranslate } from "@tolgee/react"
import { useState, useTransition } from "react"

import { makeResetCode, turnOffTwoFactorOf } from "@/app/actions"
import { ActionButton } from "@/components/action-button"
import { Copyable } from "@/components/copyable"
import { Button } from "@/components/ui/button"
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogHeader,
  DialogTitle,
  DialogTrigger,
} from "@/components/ui/dialog"

/** Helps someone else who can't log in anymore. */
export function LoginHelp({
  id,
  username,
  twoFactor,
}: {
  id: number
  username: string
  twoFactor: boolean
}) {
  const { t } = useTranslate()

  const [made, setMade] = useState<{ error?: string; code?: string }>({})
  const [pending, startTransition] = useTransition()

  return (
    <Dialog onOpenChange={() => setMade({})}>
      <DialogTrigger
        render={
          <Button
            variant="outline"
            aria-label={t("Login help: {username}", { username })}
          />
        }
      >
        {t("Login help")}
      </DialogTrigger>
      <DialogContent className="p-5 sm:max-w-md">
        <DialogHeader>
          <DialogTitle className="text-lg font-bold">
            {t("Help {username} log in", { username })}
          </DialogTitle>
          <DialogDescription>
            {t(
              'Make a code and give it to them. On the login page, they choose "Forgot your password?" and enter it there. It works once, for 24 hours.'
            )}
          </DialogDescription>
        </DialogHeader>
        {made.code ? (
          <dl className="border-t">
            <Copyable label={t("Code")} value={made.code} secret={false} />
          </dl>
        ) : (
          <div>
            <Button
              disabled={pending}
              onClick={() =>
                startTransition(async () => setMade(await makeResetCode(id)))
              }
            >
              {t("Make a code")}
            </Button>
          </div>
        )}
        {made.error && (
          <p role="alert" className="text-sm text-destructive">
            {made.error}
          </p>
        )}
        {twoFactor && (
          <div className={made.code ? undefined : "border-t pt-4"}>
            <p className="mb-3 text-sm text-muted-foreground">
              {t(
                "Did they also lose their phone and recovery codes? Then turn off two-factor login for them."
              )}
            </p>
            <ActionButton
              action={turnOffTwoFactorOf.bind(null, id)}
              label={t("Turn off two-factor login")}
            />
          </div>
        )}
      </DialogContent>
    </Dialog>
  )
}
