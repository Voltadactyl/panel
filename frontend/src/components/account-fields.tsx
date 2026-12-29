import { useId } from "react"

import type { AccountState } from "@/app/actions"
import { Input } from "@/components/ui/input"
import { Label } from "@/components/ui/label"

/** The username and password inputs, with an error below them. */
export function AccountFields({
  state,
  isNew,
}: {
  state: AccountState
  isNew: boolean
}) {
  // Next.js keeps earlier pages in the document, so fixed ids could clash.
  const id = useId()

  return (
    <>
      <div className="grid gap-2">
        <Label htmlFor={`${id}-username`}>Username</Label>
        <Input
          id={`${id}-username`}
          name="username"
          required
          maxLength={32}
          autoComplete="username"
          autoCapitalize="none"
          spellCheck={false}
          defaultValue={state.username}
        />
      </div>
      <div className="grid gap-2">
        <Label htmlFor={`${id}-password`}>Password</Label>
        <Input
          id={`${id}-password`}
          name="password"
          type="password"
          required
          autoComplete={isNew ? "new-password" : "current-password"}
          aria-describedby={isNew ? `${id}-hint` : undefined}
        />
        {isNew && (
          <p id={`${id}-hint`} className="text-xs text-muted-foreground">
            At least 12 characters
          </p>
        )}
      </div>
      {state.error && (
        <p role="alert" className="text-sm text-destructive">
          {state.error}
        </p>
      )}
    </>
  )
}
