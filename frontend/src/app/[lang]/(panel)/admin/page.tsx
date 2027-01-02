import { getTranslate, title } from "@/lib/tolgee-server"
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

export const generateMetadata = title("Admin")

export default async function AdminPage() {
  const t = await getTranslate()

  return (
    <>
      <h1 className="wordmark mb-8 text-4xl">{t("Admin")}</h1>
      <Suspense
        fallback={
          <p className="text-muted-foreground">{t("Loading admin panel…")}</p>
        }
      >
        <AdminPanel />
      </Suspense>
    </>
  )
}

async function AdminPanel() {
  const t = await getTranslate()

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
          {t("Accounts")}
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

async function Accounts({
  accounts,
  currentId,
}: {
  accounts: Account[]
  currentId?: number
}) {
  const t = await getTranslate()

  return (
    <Table className="text-base">
      <TableHeader>
        <TableRow className="hover:bg-transparent">
          <TableHead className="pl-0">{t("Name")}</TableHead>
          <TableHead className="hidden sm:table-cell">{t("Email")}</TableHead>
          <TableHead>{t("Role")}</TableHead>
          <TableHead>
            <span className="sr-only">{t("Actions")}</span>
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
                  <span className="font-semibold">
                    {`${account.first_name} ${account.last_name}`.trim() ||
                      account.username}
                  </span>
                  {account.id === currentId && (
                    <span className="text-muted-foreground"> {t("(you)")}</span>
                  )}
                  <span className="block text-sm break-all text-muted-foreground">
                    {account.username}
                  </span>
                  <span className="block text-sm break-all text-muted-foreground sm:hidden">
                    {account.email}
                  </span>
                </div>
              </div>
            </TableCell>
            <TableCell className="hidden whitespace-normal break-all sm:table-cell">
              {account.email ?? t("None")}
              {account.email && !account.email_confirmed && (
                <span className="block text-sm text-muted-foreground">
                  {t("Not confirmed")}
                </span>
              )}
            </TableCell>
            <TableCell>
              {account.is_admin ? t("Admin") : t("Member")}
              {account.two_factor && (
                <span className="block text-sm text-muted-foreground">
                  {t("Two-factor on")}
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
                    label={
                      account.is_admin ? t("Make member") : t("Make admin")
                    }
                    name={account.username}
                  />
                  <RemoveButton
                    name={account.username}
                    action={removeAccount.bind(null, account.id)}
                    label={t("Remove account")}
                    description={t(
                      "They're logged out right away and can't log in again."
                    )}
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

async function BrandSection(brand: Brand) {
  const t = await getTranslate()

  return (
    <Section
      id="brand"
      title={t("Name and logo")}
      description={t(
        "What people see at the top of the panel, on the login page and in the browser's tab."
      )}
    >
      <ActionForm
        action={saveBrandName}
        submitLabel={t("Save name")}
        savedMessage={t("Saved")}
        className="mb-8"
      >
        <Field
          label={t("Name")}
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
            alt={t("The current logo")}
            width={64}
            height={64}
            className="size-16 object-contain"
          />
        </span>
        {brand.logo && (
          <ActionButton action={removeLogo} label={t("Use the normal logo")} />
        )}
      </div>
      <LogoForm />
    </Section>
  )
}

async function CaptchaSection({ captcha }: { captcha: Captcha | null }) {
  const t = await getTranslate()

  return (
    <Section
      id="captcha"
      title={t("Captcha")}
      description={t(
        "Keeps bots from guessing passwords and signing up. Get the keys for free from one of these providers."
      )}
    >
      {captcha && (
        <div className="mb-6">
          <p className="mb-3 font-semibold">{t("The captcha is on")}</p>
          <ActionButton action={turnOffCaptcha} label={t("Turn off")} />
        </div>
      )}
      <CaptchaSettings current={captcha} />
    </Section>
  )
}

async function SignupSection({ signup_enabled, smtp }: PanelSettings) {
  const t = await getTranslate()

  return (
    <Section
      id="signup"
      title={t("Sign-up")}
      description={t(
        "Lets anyone who can open this panel create a member account. They have to confirm their email first."
      )}
    >
      <p className="mb-4 font-semibold">
        {signup_enabled ? t("Sign-up is open") : t("Sign-up is closed")}
      </p>
      {smtp || signup_enabled ? (
        <ActionButton
          action={setSignup.bind(null, !signup_enabled)}
          label={signup_enabled ? t("Close sign-up") : t("Open sign-up")}
        />
      ) : (
        <p className="text-muted-foreground">
          {t("Set up email below before you open it.")}
        </p>
      )}
    </Section>
  )
}

async function EmailSection({ smtp }: Pick<PanelSettings, "smtp">) {
  const t = await getTranslate()

  return (
    <Section
      id="smtp"
      title={t("Email")}
      description={t(
        "The mail server the panel uses to send confirmation codes. Your email provider lists these as its SMTP settings."
      )}
    >
      <ActionForm
        action={saveSmtp}
        submitLabel={t("Save email")}
        savedMessage={t("Saved")}
      >
        <SmtpFields smtp={smtp} />
      </ActionForm>
      {smtp && (
        <div className="mt-6">
          <ActionButton
            action={sendTestEmail}
            label={t("Send me a test email")}
            savedMessage={t("Sent")}
          />
        </div>
      )}
    </Section>
  )
}
