import type { Metadata } from "next"

import { savePassword } from "@/app/actions"
import { ActionForm, Field } from "@/components/action-form"
import { LoadError } from "@/components/load-error"
import { ScrollToHash } from "@/components/scroll-to-hash"
import { Section } from "@/components/section"
import { TwoFactor } from "@/components/two-factor"
import { getOwnSession } from "@/lib/session"

export const metadata: Metadata = { title: "Security settings" }

export default async function Page() {
  const session = await getOwnSession()
  if (!session.ok) return <LoadError message={session.error} />

  return (
    <>
      <Section
        id="password"
        title="Password"
        description="Changing it logs you out everywhere else."
      >
        <ActionForm
          action={savePassword}
          submitLabel="Change password"
          savedMessage="Changed"
        >
          <Field
            label="Current password"
            name="current_password"
            type="password"
            required
            autoComplete="current-password"
          />
          <Field
            label="New password"
            name="new_password"
            type="password"
            required
            autoComplete="new-password"
            hint="At least 12 characters"
          />
        </ActionForm>
      </Section>

      <Section
        id="two-factor"
        title="Two-factor login"
        description="Asks for a code from your phone after your password, also for SFTP. A stolen password isn't enough then."
      >
        <TwoFactor isOn={session.data.user.two_factor} />
      </Section>
      <ScrollToHash />
    </>
  )
}
