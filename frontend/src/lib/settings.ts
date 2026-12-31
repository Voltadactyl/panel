export type Setting = {
  title: string
  /** The tab it's on. */
  tab: string
  href: string
  /** Other words that people may search for. */
  words: string
}

const OWN: Setting[] = [
  {
    title: "Profile picture",
    tab: "Profile",
    href: "/settings#picture",
    words: "photo image avatar icon",
  },
  {
    title: "Name",
    tab: "Profile",
    href: "/settings#name",
    words: "first last username account",
  },
  {
    title: "Email address",
    tab: "Email",
    href: "/settings/email#email",
    words: "mail confirm code",
  },
  {
    title: "Password",
    tab: "Security",
    href: "/settings/security#password",
    words: "change login log in sftp",
  },
  {
    title: "Two-factor login",
    tab: "Security",
    href: "/settings/security#two-factor",
    words: "2fa mfa totp authenticator app code phone recovery",
  },
]

const FOR_ADMINS: Setting[] = [
  {
    title: "API keys",
    tab: "API keys",
    href: "/settings/api-keys#api-keys",
    words: "token billing program",
  },
  {
    title: "AI assistants",
    tab: "API keys",
    href: "/settings/api-keys#assistants",
    words: "mcp chatbot address",
  },
  {
    title: "Accounts",
    tab: "Admin",
    href: "/admin#accounts",
    words: "users members people add remove role",
  },
  {
    title: "Name and logo",
    tab: "Admin",
    href: "/admin#brand",
    words: "panel brand image icon title",
  },
  {
    title: "Sign-up",
    tab: "Admin",
    href: "/admin#signup",
    words: "signup register registration open close",
  },
  {
    title: "Captcha",
    tab: "Admin",
    href: "/admin#captcha",
    words: "bots turnstile hcaptcha recaptcha",
  },
  {
    title: "Mail server",
    tab: "Admin",
    href: "/admin#smtp",
    words: "email smtp send test",
  },
  {
    title: "Add a service",
    tab: "Admin",
    href: "/admin/services",
    words: "new create server game database app github compose docker",
  },
  {
    title: "Nodes",
    tab: "Admin",
    href: "/admin/nodes",
    words: "servers wings pterodactyl calagopus allocations ports",
  },
  {
    title: "Backup storage",
    tab: "Admin",
    href: "/admin/storage",
    words: "s3 bucket backups",
  },
  {
    title: "Registries",
    tab: "Admin",
    href: "/admin/registries",
    words: "docker private images hub ghcr login",
  },
  {
    title: "Domains",
    tab: "Admin",
    href: "/admin/domains",
    words: "subdomains cloudflare dns address",
  },
  {
    title: "Eggs",
    tab: "Admin",
    href: "/admin/eggs",
    words: "games import pterodactyl templates",
  },
  {
    title: "Activity",
    tab: "Admin",
    href: "/admin/activity",
    words: "log history audit",
  },
  {
    title: "Updates",
    tab: "Admin",
    href: "/admin/updates",
    words: "upgrade new version release panel",
  },
]

const plain = (text: string) => text.toLowerCase().replaceAll("-", " ")

/** The settings that have every word of the query, those with it in their title first. */
export function findSettings(query: string, isAdmin: boolean): Setting[] {
  const all = isAdmin ? [...OWN, ...FOR_ADMINS] : OWN
  const wanted = plain(query).split(/\s+/).filter(Boolean)
  // Goes by how words start, so "up" doesn't find "backup".
  const has = (text: string) => {
    const words = plain(text).split(" ")
    return wanted.every((part) => words.some((word) => word.startsWith(part)))
  }
  const titled = all.filter(({ title }) => has(title))
  const others = all.filter(
    (setting) =>
      !titled.includes(setting) &&
      has(`${setting.title} ${setting.tab} ${setting.words}`)
  )
  return [...titled, ...others]
}
