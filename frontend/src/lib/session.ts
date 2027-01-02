import { cookies, headers } from "next/headers"
import { redirect } from "next/navigation"
import { cache } from "react"

import { api as rawApi, type Result, type SessionStatus } from "@/lib/api"
import { backendMessages, translateAnswer } from "@/lib/backend-messages"
import { requestLanguage } from "@/lib/request-language"
import { SESSION_COOKIE, TICKET_COOKIE } from "@/lib/session-cookie"

async function token() {
  return (await cookies()).get(SESSION_COOKIE)?.value
}

/** Calls the backend, and answers in the visitor's language. */
export async function api<T>(
  path: string,
  init?: { method?: string; body?: unknown; token?: string }
): Promise<Result<T>> {
  const result = await rawApi<T>(path, init)
  const messages = await backendMessages(await requestLanguage())
  return messages ? translateAnswer(result, messages) : result
}

/** Calls the backend as the logged-in account, or sends the visitor to the page they need first. */
export async function authedApi<T>(
  path: string,
  init?: { method: string; body?: unknown }
): Promise<Result<T>> {
  const result = await api<T>(path, { ...init, token: await token() })
  if (!result.ok && result.status === 401) redirect("/login")
  if (!result.ok && result.code === "confirm_email") redirect("/confirm")
  return result
}

/** Who is logged in and how this panel looks. Asked for once per page. */
export const getSession = cache(async () =>
  api<SessionStatus>("/session", { token: await token() })
)

/** The logged-in account's session, or sends the visitor to the page they need first. */
export async function getOwnSession(): Promise<
  Result<SessionStatus & { user: NonNullable<SessionStatus["user"]> }>
> {
  const session = await getSession()
  if (!session.ok) return session
  const { user } = session.data
  if (!user) redirect("/login")
  if (user.must_confirm_email) redirect("/confirm")
  return { ok: true, data: { ...session.data, user } }
}

async function saveCookie(name: string, value: string, seconds: number) {
  const https = (await headers()).get("x-forwarded-proto") === "https"
  ;(await cookies()).set(name, value, {
    httpOnly: true,
    sameSite: "lax",
    secure: https,
    path: "/",
    maxAge: seconds,
  })
}

export async function saveSession(value: string) {
  await saveCookie(SESSION_COOKIE, value, 60 * 60 * 24 * 30)
  ;(await cookies()).delete(TICKET_COOKIE)
}

/** Remembers that the password was right, until the code is too. */
export async function saveTicket(value: string) {
  await saveCookie(TICKET_COOKIE, value, 60 * 10)
}

export async function readTicket() {
  return (await cookies()).get(TICKET_COOKIE)?.value
}

export async function endSession() {
  await api<void>("/logout", { method: "POST", token: await token() })
  ;(await cookies()).delete(SESSION_COOKIE)
}

/** The address this panel was opened with. */
export async function panelUrl() {
  const sent = await headers()
  const protocol = sent.get("x-forwarded-proto") === "https" ? "https" : "http"
  return `${protocol}://${sent.get("host") ?? "localhost"}`
}

/** The name this panel was opened with, which also leads to the server's other ports. */
export async function serverName() {
  const host = (await headers()).get("host") ?? "localhost"
  return host.replace(/:\d+$/, "").toLowerCase()
}
