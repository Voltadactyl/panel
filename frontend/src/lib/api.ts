export type ServiceStatus =
  | "building"
  | "installing"
  | "running"
  | "starting"
  | "stopping"
  | "removing"
  | "moving"
  | "reinstalling"
  | "backing_up"
  | "restoring"
  | "suspended"
  | "stopped"
  | "crashing"
  | "failed"
  | "unknown"

export type Service = {
  id: number
  name: string
  template: string
  image: string
  port: number
  public_port: number | null
  domain: string | null
  /** What players enter to join, if it has a name. */
  join: string | null
  /** The node it runs on, unless that's the panel's own server. */
  node: string | null
  created_at: number
  status: ServiceStatus
  error?: string
}

/** What an admin can let someone do with a service. */
export type Permission =
  | "console"
  | "power"
  | "files"
  | "software"
  | "backups"
  | "schedules"
  | "databases"
  | "activity"

export type ServiceDetails = Service & {
  node_id: number
  node_host: string | null
  /** How to log in to its files, if Wings does that. */
  wings: { sftp_port: number; name: string } | null
  memory_mb: number | null
  cpus: number | null
  disk_mb: number | null
  /** In bytes, once the panel has measured it. */
  disk_used: number | null
  /** The environment as NAME=value lines, if you can choose it. */
  variables: string | null
  source: Source | null
  /** The versions it can go back to, with the newest first. */
  deploys: Deploy[]
  /** The Compose file it runs, if any. */
  stack: Stack | null
  /** Why the panel can't look for new commits. */
  check_error: string | null
  /** Why moving it to another node failed. */
  move_error: string | null
  /** The services that have databases on this one. */
  used_by: string[]
  /** What was chosen for a game. */
  settings: Record<string, string>
  /** The name that players join with, also while it isn't used. */
  address: string | null
  can_have_domain: boolean
  permissions: (Permission | "admin")[]
  /** Nothing means it's your own image or repository. */
  kind: "database" | "app" | "game" | null
  has_software: boolean
  /** Whether it keeps settings in a server.properties file. */
  has_properties: boolean
  /** Whether the panel can show its players. */
  has_players: boolean
  /** The name of the egg it's from. */
  egg: string | null
  /** What an admin can choose for a game from an egg. */
  egg_settings: Game["settings"] | null
  /** Public ports besides the main one, for games from eggs. */
  extra_ports: number[]
  /** What the egg's install script printed, until the panel restarts. */
  install_log: string | null
  connection: { label: string; value: string; secret: boolean }[]
}

/** The repository a service is built from, and how its last deploy went. */
export type Source = {
  repo: string
  branch: string
  dockerfile: string
  has_token: boolean
  auto_deploy: boolean
  build_command: string
  start_command: string
  /** What kind of app it is, if the panel wrote its Dockerfile. */
  recipe: string | null
  commit: string | null
  message: string | null
  deployed_at: number | null
  error: string | null
  log: string
}

export type Deploy = {
  id: number
  repo: string
  commit: string
  message: string
  created_at: number
  is_current: boolean
}

/** A Compose file, and how its last start went. */
export type Stack = {
  /** Only admins see it. */
  file: string | null
  /** The container that gets the domain and public port. */
  main: string
  error: string | null
  log: string
  parts: { name: string; state: string }[]
}

/** A login for private Docker images. */
export type PanelUpdate = {
  version: string
  /** A newer version, if there is one. */
  new: { version: string; url: string; notes: string } | null
  is_updating: boolean
  error: string | null
  /** Why this panel can't update itself. */
  problem: string | null
}

export type Registry = { id: number; host: string; username: string }

export type Template = {
  id: string
  name: string
  description: string
  kind: "database" | "app" | "game"
  image: string
  port: number
} & Partial<Game>

/** What only templates for games have. */
export type Game = {
  memory_mb: number
  eula: string | null
  /** What an egg is listed under. */
  group?: string | null
  settings: {
    name: string
    label: string
    kind:
      | "text"
      | "number"
      | "names"
      | "line"
      | { choice: [value: string, label: string][] }
    default: string
    hint: string | null
    /** Only for eggs, where some can stay empty. */
    optional?: boolean
  }[]
}

/** A game server that comes with the panel or was imported from Pterodactyl or Pelican. */
export type Egg = {
  id: number
  name: string
  /** Who made it, which is often an email address. */
  author: string
  description: string
  /** What it's listed under, if anything. */
  group: string | null
  /** How many servers were made from it. */
  servers: number
}

export type EggDetails = Omit<Egg, "servers"> & {
  servers: { id: number; name: string }[]
  /** Labels with their images. */
  images: [string, string][]
  startup: string
  stop: string | null
  done: string[]
  /** The files that change before each start. */
  files: string[]
  /** The files that the panel can't change for it. */
  unsupported: string[]
  install: { image: string; entrypoint: string; script: string } | null
  variables: {
    name: string
    label: string
    description: string
    default: string
    rules: string[]
  }[]
  url: string | null
  imported_by: string | null
  imported_at: number | null
  /** Whether it can be downloaded. The panel didn't keep the files of older ones. */
  has_file: boolean
}

export type Node = {
  id: number
  name: string
  local: boolean
  /** Whether it only runs game servers from eggs, with Wings. */
  wings: boolean
  online: boolean
  services: number
  cpus: number | null
  memory: number | null
  address: string | null
  docker_version: string | null
  /** Such as "Wings 1.13.6". */
  wings_version: string | null
  /** Where new backups go. Nothing means the node itself. */
  bucket_id: number | null
  error: string | null
}

/** What someone needs to install Wings on a node. */
export type WingsSetup = {
  config: string
  is_encrypted: boolean
  behind_proxy: boolean
  host: string | null
}

/** The databases a service has, and the database services that can hold more. */
export type Databases = {
  databases: {
    id: number
    name: string
    host: string
    /** Whether both are on the same node. */
    reachable: boolean
    connection: { label: string; value: string; secret: boolean }[]
  }[]
  hosts: { id: number; name: string }[]
}

/** Something the panel does with a service at certain times. */
/** One of the things that a schedule does. */
export type Step =
  | { action: "start" | "stop" | "restart" | "backup" }
  | { action: "command"; command: string }
  | { action: "wait"; seconds: number }

export type Schedule = {
  id: number
  cron: string
  timezone: string
  steps: Step[]
  /** Whether it goes on after a step that failed. */
  keep_going: boolean
  /** The step it's at, counted from 0. Nothing while it isn't running. */
  step: number | null
  last_run_at: number | null
  last_error: string | null
}

/** A folder of a service. */
export type Folder = {
  path: string
  /** The folders whose contents are kept. */
  folders: string[]
  entries: {
    name: string
    kind: "folder" | "file" | "link" | "other"
    size: number
    modified: number
  }[]
}

/** Work on files that goes on in the background. */
export type FileTask = {
  id: number
  text: string
  is_done: boolean
  error: string | null
}

export type FoundFile = {
  path: string
  kind: "folder" | "file"
  /** Where the text is, unless it's in the name. */
  line: number | null
  text: string | null
}

/** What a service used in some time. */
export type UsageHistory = {
  start: number
  /** The seconds between two points. */
  step: number
  count: number
  /** Only the times when it ran. */
  points: {
    at: number
    /** 100 is one processor core. */
    cpu: number
    memory: number
    received: number
    sent: number
    players: number | null
  }[]
}

export type ApiKey = {
  id: number
  name: string
  read_only: boolean
  created_at: number
  last_used_at: number | null
}

export type Activity = {
  entries: {
    id: number
    at: number
    /** Nothing means the panel did it by itself. */
    username: string | null
    action: string
    target: string
  }[]
  has_more: boolean
}

/** A port on a node that a service can open to the internet. */
export type Allocation = {
  node_id: number
  port: number
  service_id: number | null
  service_name: string | null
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

export type Person = {
  id: number
  username: string
  first_name: string
  last_name: string
  email: string | null
  email_confirmed: boolean
  is_admin: boolean
  /** Whether it also needs a code to log in. */
  two_factor: boolean
  /** Changes with their profile picture. Nothing if they have none. */
  picture: string | null
}

export type Account = Person & { created_at: number }

/** What a panel shows instead of Voltadactyl's own name and logo. */
export type Brand = { name: string; logo: string | null }

export type Captcha = {
  provider: "turnstile" | "hcaptcha" | "recaptcha"
  site_key: string
}

export type Member = {
  user_id: number
  username: string
  first_name: string
  last_name: string
  permissions: Permission[]
  /** Changes with their profile picture. Nothing if they have none. */
  picture: string | null
}

export type Backup = {
  id: number
  automatic: boolean
  size: number | null
  error: string | null
  bucket: string | null
  node: string
  created_at: number
  finished: boolean
}

/** Storage that works like Amazon S3. */
/** A domain that game servers get a name on. */
export type Domain = {
  id: number
  domain: string
  server_ip: string
  services: number
}

/** The DNS records that a game server's name needs. */
export type Address = {
  /** Whether the panel makes them itself. */
  is_automatic: boolean
  is_ready: boolean
  records: {
    type: "A" | "AAAA" | "CNAME" | "SRV"
    name: string
    value: string
    is_right: boolean
    found: string | null
  }[]
  problem: string | null
}

export type Bucket = {
  id: number
  endpoint: string
  region: string
  bucket: string
  access_key: string
  backups: number
}

export type AddonSource = "modrinth" | "hangar" | "spigot"

/** What a Minecraft server runs, and what's installed on it. */
export type Software = {
  current: {
    type: string
    version: string
    types: [value: string, label: string][]
  } | null
  /** Nothing if it takes neither. */
  kind: "plugin" | "mod" | null
  sources: AddonSource[]
  game_version: string | null
  modpack: string | null
  installed: ({ file: string; size: number } & Partial<{
    source: AddonSource
    project: string
    name: string
    version: string
  }>)[]
  problem: string | null
}

/** A setting in a Minecraft server's server.properties. */
export type Property = {
  name: string
  /** Nothing for ones that the panel doesn't know. */
  label: string | null
  hint: string | null
  kind:
    | "switch"
    | "text"
    | { number: [least: number, most: number] }
    | { choice: [value: string, label: string][] }
  value: string
}

export type Player = { name: string; reason: string | null }

/** Who plays on a Minecraft server, and who may. */
export type Players = {
  online: { most: number; names: string[] } | null
  /** Why the panel doesn't know who's online. */
  problem: string | null
  whitelist_on: boolean | null
  whitelist: Player[]
  operators: Player[]
  banned: Player[]
}

export type PlayerAction =
  | "kick"
  | "ban"
  | "unban"
  | "make_operator"
  | "remove_operator"
  | "add_to_whitelist"
  | "remove_from_whitelist"
  | "turn_on_whitelist"
  | "turn_off_whitelist"

/** A page of plugins, mods or modpacks to install. */
export type Addons = {
  results: {
    project: string
    name: string
    description: string
    author: string | null
    icon: string | null
    downloads: number
    url: string
    /** It can only be downloaded on its own website. */
    external: boolean
  }[]
  has_more: boolean
}

export type SessionStatus = {
  setup_required: boolean
  signup_enabled: boolean
  email_enabled: boolean
  brand: Brand
  captcha: Captcha | null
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
  const file = init?.body instanceof Blob ? init.body : undefined
  if (init?.body && !file) headers.set("Content-Type", "application/json")
  if (init?.token) headers.set("Authorization", `Bearer ${init.token}`)
  let response: Response
  try {
    response = await fetch(`${base}/api${path}`, {
      method: init?.method,
      headers,
      body: file ?? (init?.body ? JSON.stringify(init.body) : undefined),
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
