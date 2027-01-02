import { message, type Translate } from "@/lib/i18n"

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
    title: message("Profile picture"),
    tab: message("Profile"),
    href: "/settings#picture",
    words: "photo image avatar icon",
  },
  {
    title: message("Name"),
    tab: message("Profile"),
    href: "/settings#name",
    words: "first last username account",
  },
  {
    title: message("Language"),
    tab: message("Profile"),
    href: "/settings#language",
    words:
      "translation english dutch german french spanish taal sprache langue idioma",
  },
  {
    title: message("Email address"),
    tab: message("Email"),
    href: "/settings/email#email",
    words: "mail confirm code",
  },
  {
    title: message("Password"),
    tab: message("Security"),
    href: "/settings/security#password",
    words: "change login log in sftp",
  },
  {
    title: message("Two-factor login"),
    tab: message("Security"),
    href: "/settings/security#two-factor",
    words: "2fa mfa totp authenticator app code phone recovery",
  },
]

const FOR_ADMINS: Setting[] = [
  {
    title: message("API keys"),
    tab: message("API keys"),
    href: "/settings/api-keys#api-keys",
    words: "token billing program",
  },
  {
    title: message("AI assistants"),
    tab: message("API keys"),
    href: "/settings/api-keys#assistants",
    words: "mcp chatbot address",
  },
  {
    title: message("Accounts"),
    tab: message("Admin"),
    href: "/admin#accounts",
    words: "users members people add remove role",
  },
  {
    title: message("Name and logo"),
    tab: message("Admin"),
    href: "/admin#brand",
    words: "panel brand image icon title",
  },
  {
    title: message("Sign-up"),
    tab: message("Admin"),
    href: "/admin#signup",
    words: "signup register registration open close",
  },
  {
    title: message("Captcha"),
    tab: message("Admin"),
    href: "/admin#captcha",
    words: "bots turnstile hcaptcha recaptcha",
  },
  {
    title: message("Mail server"),
    tab: message("Admin"),
    href: "/admin#smtp",
    words: "email smtp send test",
  },
  {
    title: message("Add a service"),
    tab: message("Admin"),
    href: "/admin/services",
    words: "new create server game database app github compose docker",
  },
  {
    title: message("Nodes"),
    tab: message("Admin"),
    href: "/admin/nodes",
    words: "servers wings pterodactyl calagopus allocations ports",
  },
  {
    title: message("Backup storage"),
    tab: message("Admin"),
    href: "/admin/storage",
    words: "s3 bucket backups",
  },
  {
    title: message("Registries"),
    tab: message("Admin"),
    href: "/admin/registries",
    words: "docker private images hub ghcr login",
  },
  {
    title: message("Domains"),
    tab: message("Admin"),
    href: "/admin/domains",
    words: "subdomains cloudflare dns address",
  },
  {
    title: message("Eggs"),
    tab: message("Admin"),
    href: "/admin/eggs",
    words: "games import pterodactyl templates",
  },
  {
    title: message("Activity"),
    tab: message("Admin"),
    href: "/admin/activity",
    words: "log history audit",
  },
  {
    title: message("Updates"),
    tab: message("Admin"),
    href: "/admin/updates",
    words: "upgrade new version release panel",
  },
]

const plain = (text: string) => text.toLowerCase().replaceAll("-", " ")

/** The settings that have every word of the query, those with it in their title first. */
export function findSettings(
  query: string,
  isAdmin: boolean,
  t: Translate
): Setting[] {
  const all = isAdmin ? [...OWN, ...FOR_ADMINS] : OWN
  const wanted = plain(query).split(/\s+/).filter(Boolean)
  // Goes by how words start, so "up" doesn't find "backup".
  const has = (text: string) => {
    const words = plain(text).split(" ")
    return wanted.every((part) => words.some((word) => word.startsWith(part)))
  }
  const titled = all.filter(({ title }) => has(`${title} ${t(title)}`))
  const others = all.filter(
    (setting) =>
      !titled.includes(setting) &&
      has(
        `${setting.title} ${t(setting.title)} ${setting.tab} ${t(setting.tab)} ${setting.words}`
      )
  )
  return [...titled, ...others]
}
