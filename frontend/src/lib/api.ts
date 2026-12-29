export type App = {
  id: number
  name: string
  image: string
  port: number
  created_at: number
}

export type Usage = { used: number; total: number }

export type Server = {
  hostname: string | null
  os: string | null
  kernel: string | null
  uptime_seconds: number | null
  cpu_count: number
  cpu_percent: number
  memory: Usage
  disk: Usage | null
}

export type Result<T> = { ok: true; data: T } | { ok: false; error: string }

/** Calls the Rust backend. Only use this on the server. */
export async function api<T>(
  path: string,
  init?: { method: string; body?: unknown }
): Promise<Result<T>> {
  const base = process.env.VOLTADACTYL_API_URL ?? "http://127.0.0.1:4000"
  let response: Response
  try {
    response = await fetch(`${base}/api${path}`, {
      method: init?.method,
      headers: init?.body ? { "Content-Type": "application/json" } : undefined,
      body: init?.body ? JSON.stringify(init.body) : undefined,
      cache: "no-store",
    })
  } catch {
    return {
      ok: false,
      error: `Can't reach the backend at ${base}. Check that it's running.`,
    }
  }
  const data = await response.json().catch(() => undefined)
  if (response.ok) return { ok: true, data }
  return {
    ok: false,
    error: data?.error ?? `The backend returned an error (${response.status}).`,
  }
}
