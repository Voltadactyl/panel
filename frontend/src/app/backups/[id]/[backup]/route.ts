import type { NextRequest } from "next/server"

import { say } from "@/lib/request-language"
import { SESSION_COOKIE } from "@/lib/session-cookie"

type Context = { params: Promise<{ id: string; backup: string }> }

/** Passes a backup on without keeping it in memory. */
export async function GET(request: NextRequest, { params }: Context) {
  const { id, backup } = await params
  const token = request.cookies.get(SESSION_COOKIE)?.value
  if (!token) return new Response(await say("Log in first."), { status: 401 })

  const base = process.env.VOLTADACTYL_API_URL ?? "http://127.0.0.1:4000"
  let response: Response
  try {
    response = await fetch(
      `${base}/api/services/${Number(id)}/backups/${Number(backup)}`,
      {
        headers: { Authorization: `Bearer ${token}` },
        cache: "no-store",
        signal: request.signal,
      }
    )
  } catch {
    return new Response(await say("The panel's backend can't be reached."), {
      status: 502,
    })
  }
  if (!response.ok) {
    const body = await response.json().catch(() => undefined)
    return new Response(await say(body?.error ?? "The download failed."), {
      status: response.status,
    })
  }
  const headers = new Headers({ "X-Content-Type-Options": "nosniff" })
  for (const name of [
    "Content-Type",
    "Content-Disposition",
    "Content-Length",
  ]) {
    const value = response.headers.get(name)
    if (value) headers.set(name, value)
  }
  return new Response(response.body, { headers })
}
