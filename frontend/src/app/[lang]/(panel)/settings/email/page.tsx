import { getTranslate, title } from "@/lib/tolgee-server"

import { ConfirmEmail } from "@/components/confirm-email"
import { EmailForm } from "@/components/email-form"
import { LoadError } from "@/components/load-error"
import { ScrollToHash } from "@/components/scroll-to-hash"
import { Section } from "@/components/section"
import type { Confirmation } from "@/lib/api"
import { authedApi, getOwnSession } from "@/lib/session"

export const generateMetadata = title("Email settings")

export default async function Page() {
  const t = await getTranslate()

  const session = await getOwnSession()
  if (!session.ok) return <LoadError message={session.error} />
  const confirmation = await authedApi<Confirmation>("/account/confirmation")
  if (!confirmation.ok) return <LoadError message={confirmation.error} />
  const { user, email_enabled } = session.data
  const pending = confirmation.data
  const canConfirm =
    email_enabled &&
    pending.email !== null &&
    (pending.email !== user.email || !user.email_confirmed)

  return (
    <>
      <Section
        id="email"
        title={t("Email")}
        description={
          email_enabled
            ? t(
                "A new address only takes effect once you enter the code we send to it."
              )
            : t(
                "This panel can't send email yet, so addresses can't be confirmed."
              )
        }
      >
        <p className="mb-6">
          <strong className="font-semibold break-all">
            {user.email ?? t("No email address")}
          </strong>
          {user.email && (
            <span className="block text-sm text-muted-foreground">
              {user.email_confirmed ? t("Confirmed") : t("Not confirmed")}
            </span>
          )}
        </p>
        {canConfirm && (
          <div className="mb-8 bg-muted p-5">
            <ConfirmEmail {...pending} />
          </div>
        )}
        <EmailForm savedMessage={email_enabled ? t("Code sent") : t("Saved")} />
      </Section>
      <ScrollToHash />
    </>
  )
}
