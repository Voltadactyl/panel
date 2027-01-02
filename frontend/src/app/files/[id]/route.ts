import type { NextRequest } from "next/server"

import { say } from "@/lib/request-language"
import { SESSION_COOKIE } from "@/lib/session-cookie"

type Context = { params: Promise<{ id: string }> }

/** Passes a file on without keeping it in memory. */
async function pass(request: NextRequest, { params }: Context) {
  const id = Number((await params).id)
  const token = request.cookies.get(SESSION_COOKIE)?.value
  if (!token)
    return Response.json({ error: await say("Log in first.") }, { status: 401 })

  const base = process.env.VOLTADACTYL_API_URL ?? "http://127.0.0.1:4000"
  const query = new URLSearchParams({
    path: request.nextUrl.searchParams.get("path") ?? "",
  })
  let response: Response
  try {
    response = await fetch(
      `${base}/api/services/${id}/files/content?${query}`,
      {
        method: request.method,
        headers: { Authorization: `Bearer ${token}` },
        body: request.body,
        cache: "no-store",
        signal: request.signal,
        // Needed to send something that's still coming in.
        duplex: "half",
      } as RequestInit
    )
  } catch {
    return Response.json(
      { error: await say("The transfer was cut short.") },
      { status: 502 }
    )
  }
  if (!response.ok) {
    const answer = await response.json().catch(() => null)
    const error = await say(answer?.error ?? "The transfer was cut short.")
    return Response.json({ error }, { status: response.status })
  }
  const headers = new Headers({ "X-Content-Type-Options": "nosniff" })
  for (const name of ["Content-Type", "Content-Disposition"]) {
    const value = response.headers.get(name)
    if (value) headers.set(name, value)
  }
  return new Response(response.body, { status: response.status, headers })
}

export const GET = pass

export async function POST(request: NextRequest, context: Context) {
  // Services can be on a domain next to the panel's, and those could otherwise upload files too.
  const origin = request.headers.get("origin")
  const host = request.headers.get("host")
  if (!origin || !URL.canParse(origin) || new URL(origin).host !== host) {
    return Response.json(
      { error: await say("Use the panel for this.") },
      { status: 403 }
    )
  }
  return pass(request, context)
}
