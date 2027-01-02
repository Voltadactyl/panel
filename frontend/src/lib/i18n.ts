export const LANGUAGES = {
  en: "English",
  nl: "Nederlands",
  de: "Deutsch",
  fr: "Français",
  es: "Español",
} as const

export type Language = keyof typeof LANGUAGES

/** Holds the language that someone chose. Without one, the browser's settings decide. */
export const LANGUAGE_COOKIE = "voltadactyl_language"

export function isLanguage(text?: string): text is Language {
  return !!text && Object.hasOwn(LANGUAGES, text)
}

/** Picks the first language of an Accept-Language header that the panel has. */
export function preferred(header: string | null): Language {
  const wanted = (header ?? "").split(",").map((part) => {
    const [name, weight] = part.trim().split(";q=")
    return { name: name.slice(0, 2).toLowerCase(), weight: Number(weight ?? 1) }
  })
  wanted.sort((one, other) => other.weight - one.weight)
  return wanted.map(({ name }) => name).find(isLanguage) ?? "en"
}

/** Pages are at /nl/admin inside Next.js, but people only see /admin. */
export function withoutLanguage(path: string): string {
  const [, first, ...rest] = path.split("/")
  return isLanguage(first) ? `/${rest.join("/")}` : path
}

/** Marks a text that's translated where it's shown, so that it gets into the messages. */
export function message<Text extends string>(text: Text): Text {
  return text
}

/** What getTranslate and useTranslate give, for functions that are used by both. */
export type Translate = (
  text: string,
  params?: Record<string, string | number>
) => string
