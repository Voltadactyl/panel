/** Sends an image of the backend on to the browser, which may already have it. */
export async function passImage(
  request: Request,
  path: string,
  token?: string
): Promise<Response> {
  const base = process.env.VOLTADACTYL_API_URL ?? "http://127.0.0.1:4000"
  const known = request.headers.get("if-none-match")
  const asked = new Headers()
  if (known) asked.set("If-None-Match", known)
  if (token) asked.set("Authorization", `Bearer ${token}`)
  let response: Response
  try {
    response = await fetch(`${base}/api${path}`, {
      headers: asked,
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
