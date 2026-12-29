"use server"

import { refresh } from "next/cache"
import { redirect } from "next/navigation"

import { api, type Account, type App } from "@/lib/api"
import { authedApi, endSession, saveSession } from "@/lib/session"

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
  const result = await authedApi<App>("/apps", {
    method: "POST",
    body: { ...values, port },
  })
  if (!result.ok) return { error: result.error, values }
  refresh()
  return {}
}

export async function removeApp(id: number): Promise<{ error?: string }> {
  const result = await authedApi<void>(`/apps/${Number(id)}`, {
    method: "DELETE",
  })
  if (!result.ok) return { error: result.error }
  refresh()
  return {}
}

export type AccountState = {
  error?: string
  username?: string
  isAdmin?: boolean
}

function readAccount(form: FormData) {
  return {
    username: String(form.get("username") ?? "").trim(),
    password: String(form.get("password") ?? ""),
  }
}

async function enter(path: "/login" | "/setup", form: FormData) {
  const body = readAccount(form)
  const result = await api<{ token: string }>(path, { method: "POST", body })
  if (!result.ok) return { error: result.error, username: body.username }
  await saveSession(result.data.token)
  redirect("/")
}

export async function logIn(
  _: AccountState,
  form: FormData
): Promise<AccountState> {
  return enter("/login", form)
}

export async function setUp(
  _: AccountState,
  form: FormData
): Promise<AccountState> {
  return enter("/setup", form)
}

export async function logOut() {
  await endSession()
}

export async function addAccount(form: FormData): Promise<AccountState> {
  const body = { ...readAccount(form), is_admin: form.get("is_admin") === "on" }
  const result = await authedApi<Account>("/users", { method: "POST", body })
  if (!result.ok) {
    return {
      error: result.error,
      username: body.username,
      isAdmin: body.is_admin,
    }
  }
  refresh()
  return {}
}

export async function setAdmin(
  id: number,
  isAdmin: boolean
): Promise<{ error?: string }> {
  const result = await authedApi<void>(`/users/${Number(id)}`, {
    method: "PATCH",
    body: { is_admin: isAdmin === true },
  })
  if (!result.ok) return { error: result.error }
  refresh()
  return {}
}

export async function removeAccount(id: number): Promise<{ error?: string }> {
  const result = await authedApi<void>(`/users/${Number(id)}`, {
    method: "DELETE",
  })
  if (!result.ok) return { error: result.error }
  refresh()
  return {}
}
