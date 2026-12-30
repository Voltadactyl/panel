import type { Metadata } from "next"
import { Suspense } from "react"

import {
  removeAccount,
  removeLogo,
  saveBrandName,
  saveSmtp,
  sendTestEmail,
  setAdmin,
  setSignup,
  turnOffCaptcha,
} from "@/app/actions"
import { ActionButton } from "@/components/action-button"
import { ActionForm, Field } from "@/components/action-form"
import { AddAccountDialog } from "@/components/add-account-dialog"
import { Avatar } from "@/components/avatar"
import { CaptchaSettings } from "@/components/captcha-settings"
import { LoadError } from "@/components/load-error"
import { LoginHelp } from "@/components/login-help"
import { LogoForm } from "@/components/logo-form"
import { RemoveButton } from "@/components/remove-button"
import { ScrollToHash } from "@/components/scroll-to-hash"
import { Section } from "@/components/section"
import { SmtpFields } from "@/components/smtp-fields"
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from "@/components/ui/table"
import type { Account, Brand, Captcha, PanelSettings } from "@/lib/api"
import { logoUrl } from "@/lib/brand"
import { authedApi, getSession } from "@/lib/session"

export const metadata: Metadata = { title: "Admin" }

export default function AdminPage() {
  return (
    <>
      <h1 className="wordmark mb-8 text-4xl">Admin</h1>
      <Suspense
        fallback={<p className="text-muted-foreground">Loading admin panel…</p>}
      >
        <AdminPanel />
      </Suspense>
    </>
  )
}

async function AdminPanel() {
  const [accounts, settings, session] = await Promise.all([
    authedApi<Account[]>("/users"),
    authedApi<PanelSettings>("/settings"),
    getSession(),
  ])
  if (!accounts.ok) return <LoadError message={accounts.error} />
  if (!settings.ok) return <LoadError message={settings.error} />
  if (!session.ok) return <LoadError message={session.error} />

  return (
    <>
      <div className="mb-4 flex items-center justify-between gap-4">
        <h2 id="accounts" className="text-xl font-bold">
          Accounts
        </h2>
        <AddAccountDialog />
      </div>
      <Accounts accounts={accounts.data} currentId={session.data.user?.id} />
      <div className="mt-12">
        <BrandSection {...session.data.brand} />
        <SignupSection {...settings.data} />
        <CaptchaSection captcha={session.data.captcha} />
        <EmailSection smtp={settings.data.smtp} />
      </div>
      <ScrollToHash />
    </>
  )
}

function Accounts({
  accounts,
  currentId,
}: {
  accounts: Account[]
  currentId?: number
}) {
  return (
    <Table className="text-base">
      <TableHeader>
        <TableRow className="hover:bg-transparent">
          <TableHead className="pl-0">Name</TableHead>
          <TableHead className="hidden sm:table-cell">Email</TableHead>
          <TableHead>Role</TableHead>
          <TableHead>
            <span className="sr-only">Actions</span>
          </TableHead>
        </TableRow>
      </TableHeader>
      <TableBody>
        {accounts.map((account) => (
          <TableRow key={account.id} className="hover:bg-transparent">
            <TableCell className="py-3 pl-0 whitespace-normal break-words">
              <div className="flex items-center gap-3">
                <Avatar
                  id={account.id}
                  picture={account.picture}
                  className="size-10"
                />
                <div className="min-w-0">
                  {" "}
                  <span className="font-semibold">
                    {`${account.first_name} ${account.last_name}`.trim() ||
                      account.username}
                  </span>
                  {account.id === currentId && (
                    <span className="text-muted-foreground"> (you)</span>
                  )}
                  <span className="block text-sm break-all text-muted-foreground">
                    {account.username}
                  </span>
                  <span className="block text-sm break-all text-muted-foreground sm:hidden">
                    {account.email}
                  </span>
                </div>
              </div>{" "}
            </TableCell>
            <TableCell className="hidden whitespace-normal break-all sm:table-cell">
              {account.email ?? "None"}
              {account.email && !account.email_confirmed && (
                <span className="block text-sm text-muted-foreground">
                  Not confirmed
                </span>
              )}
            </TableCell>
            <TableCell>
              {account.is_admin ? "Admin" : "Member"}
              {account.two_factor && (
                <span className="block text-sm text-muted-foreground">
                  Two-factor on
                </span>
              )}
            </TableCell>
            <TableCell className="w-0 pr-0">
              {account.id !== currentId && (
                <div className="flex flex-wrap items-center justify-end gap-1 sm:flex-nowrap">
                  <LoginHelp
                    id={account.id}
                    username={account.username}
                    twoFactor={account.two_factor}
                  />
                  <ActionButton
                    action={setAdmin.bind(null, account.id, !account.is_admin)}
                    label={account.is_admin ? "Make member" : "Make admin"}
                    name={account.username}
                  />
                  <RemoveButton
                    name={account.username}
                    action={removeAccount.bind(null, account.id)}
                    label="Remove account"
                    description="They're logged out right away and can't log in again."
                  />
                </div>
              )}
            </TableCell>
          </TableRow>
        ))}
      </TableBody>
    </Table>
  )
}

function BrandSection(brand: Brand) {
  return (
    <Section
      id="brand"
      title="Name and logo"
      description="What people see at the top of the panel, on the login page and in the browser's tab."
    >
      <ActionForm
        action={saveBrandName}
        submitLabel="Save name"
        savedMessage="Saved"
        className="mb-8"
      >
        <Field
          label="Name"
          name="name"
          maxLength={24}
          autoComplete="off"
          placeholder="Voltadactyl"
          defaultValue={brand.name}
        />
      </ActionForm>
      <div className="mb-5 flex items-center gap-4">
        <span className="rounded-md bg-ink p-2">
          {/* eslint-disable-next-line @next/next/no-img-element -- small icon, nothing to optimise */}
          <img
            src={logoUrl(brand)}
            alt="The current logo"
            width={64}
            height={64}
            className="size-16 object-contain"
          />
        </span>
        {brand.logo && (
          <ActionButton action={removeLogo} label="Use the normal logo" />
        )}
      </div>
      <LogoForm />
    </Section>
  )
}

function CaptchaSection({ captcha }: { captcha: Captcha | null }) {
  return (
    <Section
      id="captcha"
      title="Captcha"
      description="Keeps bots from guessing passwords and signing up. Get the keys for free from one of these providers."
    >
      {captcha && (
        <div className="mb-6">
          <p className="mb-3 font-semibold">The captcha is on</p>
          <ActionButton action={turnOffCaptcha} label="Turn off" />
        </div>
      )}
      <CaptchaSettings current={captcha} />
    </Section>
  )
}

function SignupSection({ signup_enabled, smtp }: PanelSettings) {
  return (
    <Section
      id="signup"
      title="Sign-up"
      description="Lets anyone who can open this panel create a member account. They have to confirm their email first."
    >
      <p className="mb-4 font-semibold">
        Sign-up is {signup_enabled ? "open" : "closed"}
      </p>
      {smtp || signup_enabled ? (
        <ActionButton
          action={setSignup.bind(null, !signup_enabled)}
          label={signup_enabled ? "Close sign-up" : "Open sign-up"}
        />
      ) : (
        <p className="text-muted-foreground">
          Set up email below before you open it.
        </p>
      )}
    </Section>
  )
}

function EmailSection({ smtp }: Pick<PanelSettings, "smtp">) {
  return (
    <Section
      id="smtp"
      title="Email"
      description="The mail server the panel uses to send confirmation codes. Your email provider lists these as its SMTP settings."
    >
      <ActionForm
        action={saveSmtp}
        submitLabel="Save email"
        savedMessage="Saved"
      >
        <SmtpFields smtp={smtp} />
      </ActionForm>
      {smtp && (
        <div className="mt-6">
          <ActionButton
            action={sendTestEmail}
            label="Send me a test email"
            savedMessage="Sent"
          />
        </div>
      )}
    </Section>
  )
}
