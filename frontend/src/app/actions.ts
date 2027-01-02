"use server"

import { refresh } from "next/cache"
import { redirect } from "next/navigation"
import { renderSVG } from "uqr"

import type {
  Addons,
  AddonSource,
  Address,
  FileTask,
  Folder,
  FoundFile,
  PlayerAction,
  Players,
  Property,
  Result,
  Step,
} from "@/lib/api"
import { say } from "@/lib/request-language"
import { toCron } from "@/lib/schedule"
import {
  api,
  authedApi,
  endSession,
  readTicket,
  saveSession,
  saveTicket,
  serverName,
} from "@/lib/session"

export type FormState = {
  error?: string
  saved?: boolean
  /** What was typed, to fill the form again after an error. */
  values?: Record<string, string>
}

/** Reads a form's text. Passwords are left as typed, everything else is trimmed. */
function read(form: FormData): Record<string, string> {
  return Object.fromEntries(
    [...form]
      .filter(([name]) => !name.startsWith("$"))
      .map(([name, value]) => [
        name,
        name.includes("password") ? String(value) : String(value).trim(),
      ])
  )
}

function failed(error: string, values?: Record<string, string>): FormState {
  return {
    error,
    values:
      values &&
      Object.fromEntries(
        Object.entries(values).filter(
          ([name]) => !name.includes("password") && name !== "code"
        )
      ),
  }
}

/** Reloads the page's data after a change, or reports what went wrong. */
function finish(
  result: Result<unknown>,
  values?: Record<string, string>
): FormState {
  if (!result.ok) return failed(result.error, values)
  refresh()
  return { saved: true }
}

function readPort(value: string) {
  const port = Number(value)
  return Number.isInteger(port) && port >= 1 && port <= 65535 ? port : null
}

const badPort = () => say("Enter a port from 1 to 65535.")

/** Reads how a service should be reached from outside. */
async function readAccess(
  values: Record<string, string>
): Promise<
  | { error: string }
  | { public_port: number | null; domain: string; extra_ports?: string }
> {
  const public_port = values.public_port ? readPort(values.public_port) : null
  if (values.public_port && !public_port) return { error: await badPort() }
  const domain = values.domain ?? ""
  if (domain.toLowerCase() === (await serverName())) {
    return {
      error: await say(
        "This panel already uses that domain. Pick another one."
      ),
    }
  }
  return { public_port, domain, extra_ports: values.extra_ports }
}

/** Reads the settings of a game, which have their own prefix in forms. */
function readSettings(values: Record<string, string>) {
  return Object.fromEntries(
    Object.entries(values)
      .filter(([name]) => name.startsWith("setting."))
      .map(([name, value]) => [name.slice("setting.".length), value])
  )
}

function readSource(values: Record<string, string>) {
  return {
    repo: values.repo ?? "",
    branch: values.branch ?? "",
    dockerfile: values.dockerfile ?? "",
    token: values.token_password ?? "",
    auto_deploy: values.auto_deploy === "on",
    build_command: values.build_command ?? "",
    start_command: values.start_command ?? "",
  }
}

export async function saveSource(
  id: number,
  form: FormData
): Promise<FormState> {
  const values = read(form)
  const path = `/services/${Number(id)}/source`
  const body = readSource(values)
  return finish(await authedApi(path, { method: "PUT", body }), values)
}

/** Lists the settings in a Minecraft server's own file. */
export async function loadProperties(id: number) {
  return authedApi<Property[]>(`/services/${Number(id)}/properties`)
}

export async function saveProperties(
  id: number,
  form: FormData
): Promise<FormState> {
  const { restart, ...values } = read(form)
  const path = `/services/${Number(id)}/properties`
  const result = await authedApi(path, { method: "PUT", body: values })
  if (!result.ok) return failed(result.error, { restart, ...values })
  return restart === "on" ? act(id, "restart") : { saved: true }
}

export async function deployService(id: number): Promise<FormState> {
  return act(id, "deploy")
}

/** Runs an earlier version of a service's code again. */
export async function rollBack(id: number, deploy: number): Promise<FormState> {
  return act(id, `deploys/${Number(deploy)}`)
}

export async function saveCompose(
  id: number,
  form: FormData
): Promise<FormState> {
  const values = read(form)
  const port = values.port ? readPort(values.port) : undefined
  if (port === null) return failed(await badPort(), values)
  const body = { compose: values.compose, main: values.main, port }
  const path = `/services/${Number(id)}/compose`
  return finish(await authedApi(path, { method: "PUT", body }), values)
}

export async function addRegistry(form: FormData): Promise<FormState> {
  const { token_password, ...values } = read(form)
  const body = { ...values, password: token_password }
  return finish(
    await authedApi("/registries", { method: "POST", body }),
    values
  )
}

/** Looks for a new version of the panel. */
export async function checkForUpdate(): Promise<FormState> {
  return finish(await authedApi("/update/check", { method: "POST" }))
}

/** Replaces the panel with its newest version, which stops it for a moment. */
export async function updatePanel(): Promise<FormState> {
  return finish(await authedApi("/update", { method: "POST" }))
}

export async function removeRegistry(id: number): Promise<FormState> {
  return finish(
    await authedApi(`/registries/${Number(id)}`, { method: "DELETE" })
  )
}

function readLimits(values: Record<string, string>) {
  const number = (text?: string) => (text ? Number(text) : null)
  return {
    memory_mb: number(values.memory_mb),
    cpus: number(values.cpus),
    disk_mb: number(values.disk_mb),
  }
}

export async function saveSettings(
  id: number,
  form: FormData
): Promise<FormState> {
  const values = read(form)
  const body = {
    variables: values.variables,
    settings: readSettings(values),
    ...readLimits(values),
  }
  const path = `/services/${Number(id)}/settings`
  return finish(await authedApi(path, { method: "PUT", body }), values)
}

export async function saveAccess(
  id: number,
  form: FormData
): Promise<FormState> {
  const values = read(form)
  const access = await readAccess(values)
  if ("error" in access) return failed(access.error, values)
  const path = `/services/${Number(id)}/access`
  return finish(await authedApi(path, { method: "PUT", body: access }), values)
}

export async function addService(
  template: string,
  form: FormData
): Promise<FormState> {
  const values = read(form)
  const port = values.port ? readPort(values.port) : undefined
  if (port === null) return failed(await badPort(), values)
  const access = await readAccess(values)
  if ("error" in access) return failed(access.error, values)
  const result = await authedApi<{ id: number }>("/services", {
    method: "POST",
    body: {
      ...values,
      template,
      port,
      node_id: values.node_id ? Number(values.node_id) : undefined,
      ...access,
      ...readLimits(values),
      settings: readSettings(values),
      accept_eula: values.accept_eula === "on",
      source: readSource(values),
    },
  })
  if (!result.ok) return failed(result.error, values)
  redirect(`/services/${result.data.id}`)
}

/** Something to do to a service that needs no further details. */
async function act(id: number, action: string): Promise<FormState> {
  return finish(
    await authedApi(`/services/${Number(id)}/${action}`, { method: "POST" })
  )
}

export async function startService(id: number): Promise<FormState> {
  return act(id, "start")
}

export async function stopService(id: number): Promise<FormState> {
  return act(id, "stop")
}

export async function restartService(id: number): Promise<FormState> {
  return act(id, "restart")
}

export async function reinstallService(id: number): Promise<FormState> {
  return act(id, "reinstall")
}

export async function suspendService(id: number): Promise<FormState> {
  return act(id, "suspend")
}

export async function unsuspendService(id: number): Promise<FormState> {
  return act(id, "unsuspend")
}

export async function moveService(
  id: number,
  form: FormData
): Promise<FormState> {
  const values = read(form)
  const body = {
    node_id: Number(values.node_id),
    public_port: values.public_port ? readPort(values.public_port) : null,
  }
  const path = `/services/${Number(id)}/move`
  return finish(await authedApi(path, { method: "POST", body }), values)
}

export async function addDatabase(
  id: number,
  form: FormData
): Promise<FormState> {
  const values = read(form)
  const body = { host_id: Number(values.host_id), name: values.name }
  const path = `/services/${Number(id)}/databases`
  return finish(await authedApi(path, { method: "POST", body }), values)
}

export async function removeDatabase(
  id: number,
  database: number
): Promise<FormState> {
  const path = `/services/${Number(id)}/databases/${Number(database)}`
  return finish(await authedApi(path, { method: "DELETE" }))
}

export async function removeService(id: number): Promise<FormState> {
  const result = await authedApi(`/services/${Number(id)}`, {
    method: "DELETE",
  })
  if (!result.ok) return failed(result.error)
  redirect("/")
}

/** Gets a ticket that opens one terminal within the next half minute. */
export async function openTerminal(
  id: number
): Promise<{ ticket?: string; error?: string }> {
  const result = await authedApi<{ ticket: string }>(
    `/services/${Number(id)}/terminal`,
    { method: "POST" }
  )
  return result.ok ? result.data : { error: result.error }
}

export async function sendCommand(
  id: number,
  command: string
): Promise<{ answer?: string; error?: string }> {
  const result = await authedApi<{ text: string }>(
    `/services/${Number(id)}/command`,
    { method: "POST", body: { command } }
  )
  return result.ok ? { answer: result.data.text } : { error: result.error }
}

export async function loadPlayers(id: number) {
  return authedApi<Players>(`/services/${Number(id)}/players`)
}

/** Does something to a player, or to the whitelist, and returns what the server said. */
export async function changePlayer(
  id: number,
  action: PlayerAction,
  player?: string,
  reason?: string
): Promise<{ answer?: string; error?: string }> {
  const result = await authedApi<{ text: string }>(
    `/services/${Number(id)}/players`,
    { method: "POST", body: { action, player, reason } }
  )
  return result.ok ? { answer: result.data.text } : { error: result.error }
}

/** Adds a schedule, or changes the one with this id. */
export async function saveSchedule(
  id: number,
  schedule: number | null,
  steps: Step[],
  form: FormData
): Promise<FormState> {
  const values = read(form)
  const body = {
    cron: toCron(values),
    timezone: values.timezone,
    steps,
    keep_going: values.keep_going === "on",
  }
  const path = `/services/${Number(id)}/schedules`
  const result = schedule
    ? await authedApi(`${path}/${Number(schedule)}`, { method: "PUT", body })
    : await authedApi(path, { method: "POST", body })
  return finish(result, values)
}

export async function removeSchedule(
  id: number,
  schedule: number
): Promise<FormState> {
  const path = `/services/${Number(id)}/schedules/${Number(schedule)}`
  return finish(await authedApi(path, { method: "DELETE" }))
}

/** Changes a service's files. The page asks for the new list by itself. */
async function changeFiles(
  id: number,
  path: string,
  method: string,
  body?: unknown
): Promise<{ error?: string }> {
  const result = await authedApi(`/services/${Number(id)}/files${path}`, {
    method,
    body,
  })
  return result.ok ? {} : { error: result.error }
}

export async function listFiles(id: number, path: string) {
  const query = new URLSearchParams({ path })
  return authedApi<Folder>(`/services/${Number(id)}/files?${query}`)
}

export async function readFile(id: number, path: string) {
  const query = new URLSearchParams({ path })
  return authedApi<{ text: string }>(
    `/services/${Number(id)}/files/text?${query}`
  )
}

export async function saveFile(id: number, path: string, text: string) {
  return changeFiles(id, "/text", "PUT", { path, text })
}

export async function makeFolder(id: number, path: string) {
  return changeFiles(id, "/folder", "POST", { path })
}

export async function renameFile(id: number, from: string, to: string) {
  return changeFiles(id, "/rename", "POST", { from, to })
}

export async function zipFiles(
  id: number,
  folder: string,
  names: string[],
  name: string
) {
  return changeFiles(id, "/zip", "POST", { folder, names, name })
}

export async function unzipFile(id: number, path: string, to: string) {
  return changeFiles(id, "/unzip", "POST", { path, to })
}

export async function fetchFile(
  id: number,
  url: string,
  folder: string,
  name: string
) {
  return changeFiles(id, "/fetch", "POST", { url, folder, name })
}

/** What the panel is doing with a service's files right now. */
export async function fileTask(id: number) {
  return authedApi<FileTask | null>(`/services/${Number(id)}/files/task`)
}

export async function searchFiles(id: number, path: string, text: string) {
  const query = new URLSearchParams({ path, text })
  return authedApi<FoundFile[]>(`/services/${Number(id)}/files/search?${query}`)
}

export async function removeFile(id: number, path: string) {
  return changeFiles(id, `?${new URLSearchParams({ path })}`, "DELETE")
}

export async function backUp(id: number): Promise<FormState> {
  return act(id, "backups")
}

export async function restoreBackup(
  id: number,
  backup: number
): Promise<FormState> {
  return act(id, `backups/${Number(backup)}/restore`)
}

export async function removeBackup(
  id: number,
  backup: number
): Promise<FormState> {
  const path = `/services/${Number(id)}/backups/${Number(backup)}`
  return finish(await authedApi(path, { method: "DELETE" }))
}

export async function saveMember(
  id: number,
  form: FormData
): Promise<FormState> {
  const body = {
    username: String(form.get("username") ?? ""),
    permissions: form.getAll("permission").map(String),
  }
  const path = `/services/${Number(id)}/members`
  const values = {
    username: body.username,
    permission: body.permissions.join(),
  }
  return finish(await authedApi(path, { method: "PUT", body }), values)
}

export async function removeMember(
  id: number,
  user: number
): Promise<FormState> {
  const path = `/services/${Number(id)}/members/${Number(user)}`
  return finish(await authedApi(path, { method: "DELETE" }))
}

export async function saveSoftware(
  id: number,
  form: FormData
): Promise<FormState> {
  const body = read(form)
  const path = `/services/${Number(id)}/software`
  return finish(await authedApi(path, { method: "PUT", body }), body)
}

export async function searchAddons(
  id: number,
  search: {
    source: AddonSource
    query: string
    page: number
    modpacks: boolean
  }
) {
  const query = new URLSearchParams({
    source: search.source,
    query: search.query,
    page: String(search.page),
    modpacks: String(search.modpacks),
  })
  return authedApi<Addons>(`/services/${Number(id)}/software/search?${query}`)
}

export async function installAddon(
  id: number,
  source: AddonSource,
  project: string
): Promise<FormState> {
  const path = `/services/${Number(id)}/software/addons`
  const body = { source, project }
  return finish(await authedApi(path, { method: "POST", body }))
}

export async function removeAddon(
  id: number,
  file: string
): Promise<FormState> {
  const query = new URLSearchParams({ file })
  const path = `/services/${Number(id)}/software/addons?${query}`
  return finish(await authedApi(path, { method: "DELETE" }))
}

export async function installModpack(
  id: number,
  project: string
): Promise<FormState> {
  const path = `/services/${Number(id)}/software/modpack`
  return finish(await authedApi(path, { method: "POST", body: { project } }))
}

const AFTER = {
  "/login": "/",
  "/setup": "/setup/email",
  "/signup": "/confirm",
}

async function enter(
  path: keyof typeof AFTER,
  form: FormData
): Promise<FormState> {
  const body = read(form)
  const result = await api<{ token: string } | { ticket: string }>(path, {
    method: "POST",
    body,
  })
  if (!result.ok) return failed(result.error, body)
  if ("ticket" in result.data) {
    await saveTicket(result.data.ticket)
    redirect("/login/code")
  }
  await saveSession(result.data.token)
  redirect(AFTER[path])
}

export async function logIn(form: FormData): Promise<FormState> {
  return enter("/login", form)
}

export async function setUp(form: FormData): Promise<FormState> {
  return enter("/setup", form)
}

export async function signUp(form: FormData): Promise<FormState> {
  return enter("/signup", form)
}

export async function logOut() {
  await endSession()
}

export async function sendCode(): Promise<FormState> {
  return finish(
    await authedApi("/account/confirmation/send", { method: "POST" })
  )
}

export async function confirmEmail(form: FormData): Promise<FormState> {
  const body = read(form)
  return finish(
    await authedApi("/account/confirmation", { method: "POST", body })
  )
}

export async function saveProfile(form: FormData): Promise<FormState> {
  const body = read(form)
  return finish(
    await authedApi("/account/profile", { method: "PUT", body }),
    body
  )
}

export async function savePicture(form: FormData): Promise<FormState> {
  const body = form.get("picture")
  if (!(body instanceof File) || !body.size)
    return failed(await say("Pick an image."))
  return finish(await authedApi("/account/picture", { method: "PUT", body }))
}

export async function removePicture(): Promise<FormState> {
  return finish(await authedApi("/account/picture", { method: "DELETE" }))
}

export async function saveEmail(form: FormData): Promise<FormState> {
  const body = read(form)
  return finish(
    await authedApi("/account/email", { method: "PUT", body }),
    body
  )
}

export async function savePassword(form: FormData): Promise<FormState> {
  const body = read(form)
  return finish(await authedApi("/account/password", { method: "PUT", body }))
}

export async function addAccount(form: FormData): Promise<FormState> {
  const values = read(form)
  const body = { ...values, is_admin: values.is_admin === "on" }
  return finish(await authedApi("/users", { method: "POST", body }), values)
}

export async function setAdmin(
  id: number,
  isAdmin: boolean
): Promise<FormState> {
  const body = { is_admin: isAdmin === true }
  return finish(
    await authedApi(`/users/${Number(id)}`, { method: "PATCH", body })
  )
}

export async function removeAccount(id: number): Promise<FormState> {
  return finish(await authedApi(`/users/${Number(id)}`, { method: "DELETE" }))
}

export async function addApiKey(
  form: FormData
): Promise<FormState & { key?: string }> {
  const values = read(form)
  const body = { name: values.name, read_only: values.read_only === "on" }
  const result = await authedApi<{ key: string }>("/keys", {
    method: "POST",
    body,
  })
  const state = finish(result, values)
  return result.ok ? { ...state, key: result.data.key } : state
}

export async function removeApiKey(id: number): Promise<FormState> {
  return finish(await authedApi(`/keys/${Number(id)}`, { method: "DELETE" }))
}

export async function addWings(form: FormData): Promise<FormState> {
  const values = read(form)
  const sftp_port = readPort(values.sftp_port)
  if (!sftp_port) return failed(await badPort(), values)
  const behind_proxy = values.behind_proxy === "on"
  const body = { ...values, sftp_port, behind_proxy }
  const result = await authedApi<{ id: number }>("/nodes/wings", {
    method: "POST",
    body,
  })
  if (!result.ok) return failed(result.error, values)
  redirect(`/admin/nodes/${result.data.id}`)
}

export async function removeNode(id: number): Promise<FormState> {
  return finish(await authedApi(`/nodes/${Number(id)}`, { method: "DELETE" }))
}

export async function addAllocations(
  node: number,
  form: FormData
): Promise<FormState> {
  const body = read(form)
  const path = `/nodes/${Number(node)}/allocations`
  return finish(await authedApi(path, { method: "POST", body }), body)
}

export async function removeAllocation(
  node: number,
  port: number
): Promise<FormState> {
  const path = `/nodes/${Number(node)}/allocations/${Number(port)}`
  return finish(await authedApi(path, { method: "DELETE" }))
}

export async function setSignup(enabled: boolean): Promise<FormState> {
  const body = { enabled: enabled === true }
  return finish(await authedApi("/settings/signup", { method: "PUT", body }))
}

export async function saveSmtp(form: FormData): Promise<FormState> {
  const values = read(form)
  const port = readPort(values.port)
  if (!port) return failed(await badPort(), values)
  const body = { ...values, port }
  return finish(
    await authedApi("/settings/smtp", { method: "PUT", body }),
    values
  )
}

export async function sendTestEmail(): Promise<FormState> {
  return finish(await authedApi("/settings/smtp/test", { method: "POST" }))
}

/** Saves the mail server during setup and tries it by sending the admin their code. */
export async function setUpEmail(form: FormData): Promise<FormState> {
  const saved = await saveSmtp(form)
  if (saved.error) return saved
  const sent = await authedApi("/account/confirmation/send", { method: "POST" })
  // 429 means a code was sent less than a minute ago, which is just as good.
  if (!sent.ok && sent.status !== 429) return failed(sent.error, read(form))
  redirect("/setup/confirm")
}

export async function setUpAccess(form: FormData): Promise<FormState> {
  const result = await setSignup(read(form).access === "open")
  if (result.error) return result
  redirect("/")
}

export async function addDomain(form: FormData): Promise<FormState> {
  const { token_password, ...values } = read(form)
  const body = {
    ...values,
    token: token_password,
    for_existing: values.for_existing === "on",
  }
  return finish(await authedApi("/domains", { method: "POST", body }), values)
}

export async function removeDomain(id: number): Promise<FormState> {
  return finish(await authedApi(`/domains/${Number(id)}`, { method: "DELETE" }))
}

export async function saveAddress(
  id: number,
  form: FormData
): Promise<FormState> {
  const { place, name = "", own = "" } = read(form)
  const label = name.trim()
  const values = { place, name, own }
  if (place === "own" ? !own.trim() : place && !label) {
    return failed(await say("Enter a name, or choose None."), values)
  }
  const address = place === "own" ? own : place ? `${label}.${place}` : ""
  const path = `/services/${Number(id)}/address`
  return finish(
    await authedApi(path, { method: "PUT", body: { address } }),
    values
  )
}

/** The DNS records of a game server's name, and whether they work. */
export async function checkAddress(id: number) {
  return authedApi<Address | null>(`/services/${Number(id)}/address`)
}

export async function addBucket(form: FormData): Promise<FormState> {
  const { secret_password, ...values } = read(form)
  const body = { ...values, secret_key: secret_password }
  return finish(await authedApi("/buckets", { method: "POST", body }), values)
}

export async function removeBucket(id: number): Promise<FormState> {
  return finish(await authedApi(`/buckets/${Number(id)}`, { method: "DELETE" }))
}

export async function chooseBucket(
  node: number,
  form: FormData
): Promise<FormState> {
  const values = read(form)
  const body = { bucket_id: values.bucket_id ? Number(values.bucket_id) : null }
  const path = `/nodes/${Number(node)}/bucket`
  return finish(await authedApi(path, { method: "PUT", body }), values)
}

async function readEgg(form: FormData) {
  const file = form.get("file")
  const url = String(form.get("url") ?? "").trim()
  return { url, egg: file instanceof File ? await file.text() : "" }
}

export async function importEgg(form: FormData): Promise<FormState> {
  const group = String(form.get("group") ?? "")
  const body = { ...(await readEgg(form)), group }
  return finish(await authedApi("/eggs", { method: "POST", body }), {
    url: body.url,
    group,
  })
}

export async function setEggGroup(
  id: number,
  form: FormData
): Promise<FormState> {
  const body = { group: String(form.get("group") ?? "") }
  const path = `/eggs/${Number(id)}/group`
  return finish(await authedApi(path, { method: "PUT", body }), body)
}

/** Replaces an egg with a newer version of it. */
export async function updateEgg(
  id: number,
  form: FormData
): Promise<FormState> {
  const body = await readEgg(form)
  const path = `/eggs/${Number(id)}`
  return finish(await authedApi(path, { method: "PUT", body }), {
    url: body.url,
  })
}

export async function removeEgg(id: number): Promise<FormState> {
  const result = await authedApi(`/eggs/${Number(id)}`, { method: "DELETE" })
  if (!result.ok) return failed(result.error)
  redirect("/admin/eggs")
}

export async function saveBrandName(form: FormData): Promise<FormState> {
  const body = read(form)
  return finish(
    await authedApi("/settings/name", { method: "PUT", body }),
    body
  )
}

export async function saveLogo(form: FormData): Promise<FormState> {
  const body = form.get("logo")
  if (!(body instanceof File) || !body.size)
    return failed(await say("Pick an image."))
  return finish(await authedApi("/settings/logo", { method: "PUT", body }))
}

export async function removeLogo(): Promise<FormState> {
  return finish(await authedApi("/settings/logo", { method: "DELETE" }))
}

export async function saveCaptcha(form: FormData): Promise<FormState> {
  const { secret_password, ...values } = read(form)
  const body = { ...values, secret: secret_password }
  return finish(
    await authedApi("/settings/captcha", { method: "PUT", body }),
    values
  )
}

export async function turnOffCaptcha(): Promise<FormState> {
  const body = { provider: null }
  return finish(await authedApi("/settings/captcha", { method: "PUT", body }))
}

export async function logInWithCode(form: FormData): Promise<FormState> {
  const { code } = read(form)
  const result = await api<{ token: string }>("/login/code", {
    method: "POST",
    body: { ticket: (await readTicket()) ?? "", code },
  })
  if (!result.ok) return failed(result.error)
  await saveSession(result.data.token)
  redirect("/")
}

/** Asks for an emailed code to choose a new password with. */
export async function forgotPassword(form: FormData): Promise<FormState> {
  const values = read(form)
  const result = await api("/password/forgot", { method: "POST", body: values })
  return result.ok ? { saved: true } : failed(result.error, values)
}

export async function resetPassword(form: FormData): Promise<FormState> {
  const values = read(form)
  const result = await api("/password/reset", {
    method: "POST",
    body: {
      username: values.username,
      code: values.code,
      password: values.new_password,
    },
  })
  if (!result.ok) return failed(result.error, values)
  redirect("/login?changed")
}

/** Makes a code for someone who can't log in. */
export async function makeResetCode(
  id: number
): Promise<{ error?: string; code?: string }> {
  const result = await authedApi<{ code: string }>(
    `/users/${Number(id)}/code`,
    { method: "POST" }
  )
  return result.ok ? result.data : { error: result.error }
}

export async function turnOffTwoFactorOf(id: number): Promise<FormState> {
  return finish(
    await authedApi(`/users/${Number(id)}/two-factor`, { method: "DELETE" })
  )
}

/** Makes a secret for someone's authenticator app, also as a picture to scan. */
export async function startTwoFactor(
  form: FormData
): Promise<FormState & { secret?: string; qr?: string }> {
  const result = await authedApi<{ secret: string; url: string }>(
    "/account/two-factor",
    { method: "POST", body: read(form) }
  )
  if (!result.ok) return failed(result.error)
  const svg = renderSVG(result.data.url, { border: 4 })
  return {
    secret: result.data.secret,
    qr: `data:image/svg+xml,${encodeURIComponent(svg)}`,
  }
}

/** Returns recovery codes, which are only shown once. */
export async function turnOnTwoFactor(
  form: FormData
): Promise<FormState & { codes?: string[] }> {
  const result = await authedApi<{ codes: string[] }>("/account/two-factor", {
    method: "PUT",
    body: read(form),
  })
  if (!result.ok) return failed(result.error)
  refresh()
  return { saved: true, codes: result.data.codes }
}

export async function turnOffTwoFactor(form: FormData): Promise<FormState> {
  return finish(
    await authedApi("/account/two-factor", {
      method: "DELETE",
      body: read(form),
    })
  )
}
