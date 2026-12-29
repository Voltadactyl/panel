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

type Person = {
  id: number
  username: string
  first_name: string
  last_name: string
  email: string | null
  email_confirmed: boolean
  is_admin: boolean
}

export type Account = Person & { created_at: number }

export type SessionStatus = {
  setup_required: boolean
  signup_enabled: boolean
  email_enabled: boolean
  user: (Person & { must_confirm_email: boolean }) | null
}

export type Confirmation = { email: string | null; code_sent: boolean }

export type PanelSettings = {
  signup_enabled: boolean
  smtp: {
    host: string
    port: number
    security: "starttls" | "tls" | "none"
    username: string
    has_password: boolean
    from: string
  } | null
}

export type Result<T> =
  | { ok: true; data: T }
  | { ok: false; error: string; status?: number; code?: string }

/** Calls the Rust backend. Only use this on the server. */
export async function api<T>(
  path: string,
  init?: { method?: string; body?: unknown; token?: string }
): Promise<Result<T>> {
  const base = process.env.VOLTADACTYL_API_URL ?? "http://127.0.0.1:4000"
  const headers = new Headers()
  if (init?.body) headers.set("Content-Type", "application/json")
  if (init?.token) headers.set("Authorization", `Bearer ${init.token}`)
  let response: Response
  try {
    response = await fetch(`${base}/api${path}`, {
      method: init?.method,
      headers,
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
    status: response.status,
    code: data?.code,
    error: data?.error ?? `The backend returned an error (${response.status}).`,
  }
}
