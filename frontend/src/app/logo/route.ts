/** The logo that this panel's admin chose. */
export async function GET(request: Request) {
  const base = process.env.VOLTADACTYL_API_URL ?? "http://127.0.0.1:4000"
  const known = request.headers.get("if-none-match")
  let response: Response
  try {
    response = await fetch(`${base}/api/logo`, {
      headers: known ? { "If-None-Match": known } : {},
      cache: "no-store",
    })
  } catch {
    return new Response(null, { status: 502 })
  }
  const headers = new Headers({ "X-Content-Type-Options": "nosniff" })
  for (const name of ["Content-Type", "ETag", "Cache-Control"]) {
    const value = response.headers.get(name)
    if (value) headers.set(name, value)
  }
  return new Response(response.body, { status: response.status, headers })
}
