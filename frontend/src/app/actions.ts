"use server"

import { refresh } from "next/cache"

import { api, type App } from "@/lib/api"

export type AddAppState = {
  error?: string
  values?: { name: string; image: string; port: string }
}

export async function addApp(form: FormData): Promise<AddAppState> {
  const values = {
    name: String(form.get("name") ?? "").trim(),
    image: String(form.get("image") ?? "").trim(),
    port: String(form.get("port") ?? "").trim(),
  }
  const port = Number(values.port)
  if (!Number.isInteger(port) || port < 1 || port > 65535) {
    return { error: "Enter a port from 1 to 65535.", values }
  }
  const result = await api<App>("/apps", {
    method: "POST",
    body: { ...values, port },
  })
  if (!result.ok) return { error: result.error, values }
  refresh()
  return {}
}

export async function removeApp(id: number): Promise<{ error?: string }> {
  const result = await api<void>(`/apps/${Number(id)}`, { method: "DELETE" })
  if (!result.ok) return { error: result.error }
  refresh()
  return {}
}
