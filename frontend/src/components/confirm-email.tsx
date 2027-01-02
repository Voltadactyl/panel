import { getTranslate, T } from "@/lib/tolgee-server"
import { confirmEmail, sendCode } from "@/app/actions"
import { ActionButton } from "@/components/action-button"
import { ActionForm } from "@/components/action-form"
import { CodeField } from "@/components/code-field"
import type { Confirmation } from "@/lib/api"

/** Asks for the emailed code, or offers to send one. */
export async function ConfirmEmail({ email, code_sent }: Confirmation) {
  const t = await getTranslate()

  if (!code_sent) {
    return (
      <div className="grid gap-5">
        <p className="text-muted-foreground">
          <T
            keyName={"We'll send a code to <b>{email}</b>."}
            params={{
              email,
              b: <strong className="break-all text-foreground" />,
            }}
          />
        </p>
        <ActionButton action={sendCode} label={t("Send code")} />
      </div>
    )
  }

  return (
    <div className="grid gap-5">
      <p className="text-muted-foreground">
        <T
          keyName={
            "Enter the code we sent to <b>{email}</b>. It works for 15 minutes."
          }
          params={{
            email,
            b: <strong className="break-all text-foreground" />,
          }}
        />
      </p>
      <ActionForm action={confirmEmail} submitLabel={t("Confirm email")}>
        <CodeField />
      </ActionForm>
      <ActionButton
        action={sendCode}
        label={t("Send a new code")}
        savedMessage={t("Sent")}
      />
    </div>
  )
}
