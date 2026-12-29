import { type NextRequest, NextResponse } from "next/server"

import { SESSION_COOKIE } from "@/lib/session-cookie"

/** Skips straight to the login page without a session. The backend does the real check. */
export function proxy(request: NextRequest) {
  if (request.cookies.has(SESSION_COOKIE)) return NextResponse.next()
  const url = request.nextUrl.clone()
  url.pathname = "/login"
  url.search = ""
  return NextResponse.redirect(url)
}

export const config = {
  matcher: [
    "/",
    "/services/:path*",
    "/nodes/:path*",
    "/activity",
    "/admin",
    "/settings",
    "/confirm",
  ],
}
