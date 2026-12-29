import { confirmEmail, sendCode } from "@/app/actions"
import { ActionButton } from "@/components/action-button"
import { ActionForm, Field } from "@/components/action-form"
import type { Confirmation } from "@/lib/api"

/** Asks for the emailed code, or offers to send one. */
export function ConfirmEmail({ email, code_sent }: Confirmation) {
  if (!code_sent) {
    return (
      <div className="grid gap-5">
        <p className="text-muted-foreground">
          We&apos;ll send a code to{" "}
          <strong className="break-all text-foreground">{email}</strong>.
        </p>
        <ActionButton action={sendCode} label="Send code" />
      </div>
    )
  }

  return (
    <div className="grid gap-5">
      <p className="text-muted-foreground">
        Enter the code we sent to{" "}
        <strong className="break-all text-foreground">{email}</strong>. It works
        for 15 minutes.
      </p>
      <ActionForm action={confirmEmail} submitLabel="Confirm email">
        <Field
          label="Code"
          name="code"
          required
          inputMode="numeric"
          autoComplete="one-time-code"
          maxLength={8}
          className="w-40 tracking-widest tabular-nums"
        />
      </ActionForm>
      <ActionButton
        action={sendCode}
        label="Send a new code"
        savedMessage="Sent"
      />
    </div>
  )
}
