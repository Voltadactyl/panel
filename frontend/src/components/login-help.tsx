"use client"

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
  const [made, setMade] = useState<{ error?: string; code?: string }>({})
  const [pending, startTransition] = useTransition()

  return (
    <Dialog onOpenChange={() => setMade({})}>
      <DialogTrigger
        render={
          <Button variant="outline" aria-label={`Login help: ${username}`} />
        }
      >
        Login help
      </DialogTrigger>
      <DialogContent className="p-5 sm:max-w-md">
        <DialogHeader>
          <DialogTitle className="text-lg font-bold">
            Help {username} log in
          </DialogTitle>
          <DialogDescription>
            Make a code and give it to them. On the login page, they choose
            &quot;Forgot your password?&quot; and enter it there. It works once,
            for 24 hours.
          </DialogDescription>
        </DialogHeader>
        {made.code ? (
          <dl className="border-t">
            <Copyable label="Code" value={made.code} secret={false} />
          </dl>
        ) : (
          <div>
            <Button
              disabled={pending}
              onClick={() =>
                startTransition(async () => setMade(await makeResetCode(id)))
              }
            >
              Make a code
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
              Did they also lose their phone and recovery codes? Then turn off
              two-factor login for them.
            </p>
            <ActionButton
              action={turnOffTwoFactorOf.bind(null, id)}
              label="Turn off two-factor login"
            />
          </div>
        )}
      </DialogContent>
    </Dialog>
  )
}
