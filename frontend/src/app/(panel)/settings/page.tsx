import type { Metadata } from "next"
import { redirect } from "next/navigation"
import { Suspense } from "react"

import { savePassword, saveProfile } from "@/app/actions"
import { NameFields } from "@/components/account-fields"
import { ActionForm, Field } from "@/components/action-form"
import { ApiKeys } from "@/components/api-keys"
import { ConfirmEmail } from "@/components/confirm-email"
import { Copyable } from "@/components/copyable"
import { EmailForm } from "@/components/email-form"
import { LoadError } from "@/components/load-error"
import { Section } from "@/components/section"
import { TwoFactor } from "@/components/two-factor"
import type { ApiKey, Confirmation } from "@/lib/api"
import { authedApi, getSession, panelUrl } from "@/lib/session"

export const metadata: Metadata = { title: "Settings" }

export default function SettingsPage() {
  return (
    <>
      <h1 className="wordmark mb-8 text-4xl">Settings</h1>
      <Suspense
        fallback={<p className="text-muted-foreground">Loading settings…</p>}
      >
        <Settings />
      </Suspense>
    </>
  )
}

async function Settings() {
  const [session, confirmation, keys] = await Promise.all([
    getSession(),
    authedApi<Confirmation>("/account/confirmation"),
    // Only admins can have these, so this fails for everyone else.
    authedApi<ApiKey[]>("/keys"),
  ])
  if (!session.ok) return <LoadError message={session.error} />
  if (!confirmation.ok) return <LoadError message={confirmation.error} />
  const { user, email_enabled } = session.data
  if (!user) redirect("/login")
  if (user.must_confirm_email) redirect("/confirm")

  const pending = confirmation.data
  const canConfirm =
    email_enabled &&
    pending.email !== null &&
    (pending.email !== user.email || !user.email_confirmed)

  return (
    <>
      <Section
        title="Profile"
        description={`Your username is ${user.username}. It can't be changed.`}
      >
        <ActionForm
          action={saveProfile}
          submitLabel="Save profile"
          savedMessage="Saved"
        >
          <NameFields firstName={user.first_name} lastName={user.last_name} />
        </ActionForm>
      </Section>

      <Section
        title="Email"
        description={
          email_enabled
            ? "A new address only takes effect once you enter the code we send to it."
            : "This panel can't send email yet, so addresses can't be confirmed."
        }
      >
        <p className="mb-6">
          <strong className="font-semibold break-all">
            {user.email ?? "No email address"}
          </strong>
          {user.email && (
            <span className="block text-sm text-muted-foreground">
              {user.email_confirmed ? "Confirmed" : "Not confirmed"}
            </span>
          )}
        </p>
        {canConfirm && (
          <div className="mb-8 bg-muted p-5">
            <ConfirmEmail {...pending} />
          </div>
        )}
        <EmailForm savedMessage={email_enabled ? "Code sent" : "Saved"} />
      </Section>

      <Section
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
        title="Two-factor login"
        description="Asks for a code from your phone after your password, also for SFTP. A stolen password isn't enough then."
      >
        <TwoFactor isOn={user.two_factor} />
      </Section>

      {keys.ok && (
        <Section
          title="API keys"
          description="Let other programs, such as a billing system, manage services and nodes. They can't change accounts or panel settings."
        >
          <ApiKeys keys={keys.data} />
          <div className="mt-10">
            <h3 className="font-semibold">AI assistants</h3>
            <p className="mt-1 mb-3 text-sm text-muted-foreground">
              An assistant that supports MCP can manage services with this
              address and an API key as its bearer token.
            </p>
            <dl className="border-t">
              <Copyable
                label="MCP address"
                value={`${await panelUrl()}/api/mcp`}
                secret={false}
              />
            </dl>
          </div>
        </Section>
      )}
    </>
  )
}
