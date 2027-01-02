import { type NextRequest, NextResponse } from "next/server"

import { isLanguage, LANGUAGE_COOKIE, preferred } from "@/lib/i18n"
import { SESSION_COOKIE } from "@/lib/session-cookie"

const OPEN = /^\/(login|signup|setup|forgot)(\/|$)/

/**
 * Shows the page in the visitor's language, without it in the address.
 * Also skips straight to the login page without a session. The backend does the real check.
 */
export function proxy(request: NextRequest) {
  const url = request.nextUrl.clone()
  if (!OPEN.test(url.pathname) && !request.cookies.has(SESSION_COOKIE)) {
    url.pathname = "/login"
    url.search = ""
    return NextResponse.redirect(url)
  }
  const chosen = request.cookies.get(LANGUAGE_COOKIE)?.value
  const language = isLanguage(chosen)
    ? chosen
    : preferred(request.headers.get("accept-language"))
  url.pathname = `/${language}${url.pathname}`
  return NextResponse.rewrite(url)
}

export const config = {
  matcher: [
    "/",
    "/login/:path*",
    "/signup/:path*",
    "/setup/:path*",
    "/forgot/:path*",
    "/services/:path*",
    "/admin/:path*",
    "/settings/:path*",
    "/confirm",
  ],
}
