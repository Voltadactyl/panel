"use client"

import { useActionState } from "react"

import { type AccountState, logIn, setUp } from "@/app/actions"
import { AccountFields } from "@/components/account-fields"
import { Button } from "@/components/ui/button"

export function AuthForm({ mode }: { mode: "login" | "setup" }) {
  const isNew = mode === "setup"
  const [state, action, pending] = useActionState<AccountState, FormData>(
    isNew ? setUp : logIn,
    {}
  )

  return (
    <form action={action} className="grid gap-5">
      <AccountFields state={state} isNew={isNew} />
      <Button type="submit" size="lg" disabled={pending}>
        {isNew ? "Create account" : "Log in"}
      </Button>
    </form>
  )
}
