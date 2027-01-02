import { getTranslate } from "@/lib/tolgee-server"
import { message } from "@/lib/i18n"
import { redirect } from "next/navigation"

import { getSession } from "@/lib/session"

const STEPS = [
  message("Your account"),
  message("Email"),
  message("Confirm"),
  message("Who can join"),
]

/** The heading of a first-time setup page, with how far along it is. */
export async function SetupStep({
  step,
  title,
  children,
}: {
  step: 1 | 2 | 3 | 4
  title: string
  children: React.ReactNode
}) {
  const t = await getTranslate()

  return (
    <div className="mb-8">
      <ol aria-label={t("Setup steps")} className="mb-8 grid grid-cols-4 gap-2">
        {STEPS.map((name, index) => (
          <li
            key={name}
            aria-current={index + 1 === step ? "step" : undefined}
            className={
              index < step
                ? "border-t-4 border-primary pt-2 text-xs font-medium"
                : "border-t-4 border-border pt-2 text-xs text-muted-foreground"
            }
          >
            {t(name)}
          </li>
        ))}
      </ol>
      <h1 className="wordmark mb-3 text-3xl">{title}</h1>
      <p className="text-muted-foreground">{children}</p>
    </div>
  )
}

/** Only admins can continue with setup. Everyone else goes to the panel. */
export async function requireAdmin() {
  const session = await getSession()
  if (!session.ok) return session
  if (!session.data.user) redirect("/login")
  if (!session.data.user.is_admin) redirect("/")
  return { ok: true as const, data: session.data, user: session.data.user }
}
