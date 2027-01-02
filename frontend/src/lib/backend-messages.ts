import type { Language } from "@/lib/i18n"

type Messages = Record<string, string>

const FILES: Record<Language, () => Promise<{ default: Messages }>> = {
  en: () => import("@/messages/backend/en.json"),
  nl: () => import("@/messages/backend/nl.json"),
  de: () => import("@/messages/backend/de.json"),
  fr: () => import("@/messages/backend/fr.json"),
  es: () => import("@/messages/backend/es.json"),
}

/** Fields with fixed texts of the backend. */
const FIXED = new Set(["label", "hint", "description", "action"])
/** Fields with errors, which can have names or reasons in them. */
const ERRORS = new Set([
  "error",
  "problem",
  "check_error",
  "move_error",
  "last_error",
])
/** Fields with a list of values and how to call them. */
const CHOICES = new Set(["choice", "types"])

type Pattern = { match: RegExp; names: string[]; translated: string }

const known = new WeakMap<Messages, Pattern[]>()

/** The texts with {names} in them, those with the most other text first. */
function patterns(messages: Messages): Pattern[] {
  const found = known.get(messages)
  if (found) return found
  const fixed = (text: string) => text.replace(/\{\w+\}/g, "").length
  const made = Object.entries(messages)
    .filter(([english, translated]) => english.includes("{") && translated)
    .sort(([one], [other]) => fixed(other) - fixed(one))
    .map(([english, translated]) => {
      const names: string[] = []
      const pattern = english
        .split(/(\{\w+\})/)
        .map((part) => {
          if (!/^\{\w+\}$/.test(part)) {
            return part.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")
          }
          names.push(part)
          return "([^]+?)"
        })
        .join("")
      return { match: new RegExp(`^${pattern}$`), names, translated }
    })
  known.set(messages, made)
  return made
}

/** Translates a text of the backend, or gives it back if it's unknown. */
export function translate(text: string, messages: Messages): string {
  if (messages[text]) return messages[text]
  for (const pattern of patterns(messages)) {
    const match = pattern.match.exec(text)
    if (!match) continue
    return pattern.translated.replace(/\{\w+\}/g, (name) => {
      const value = match[pattern.names.indexOf(name) + 1] ?? name
      // The reason for an error can be a text of the backend too.
      return translate(value, messages)
    })
  }
  return text
}

/** Translates the texts in an answer of the backend, and leaves the rest alone. */
export function translateAnswer<T>(answer: T, messages: Messages): T {
  const walk = (value: unknown, field?: string): unknown => {
    if (typeof value === "string") {
      if (!field) return value
      if (ERRORS.has(field)) return translate(value, messages)
      return FIXED.has(field) ? messages[value] || value : value
    }
    if (Array.isArray(value)) {
      if (field && CHOICES.has(field)) {
        return value.map(([id, label]) => [id, messages[label] || label])
      }
      return value.map((item) => walk(item))
    }
    if (value && typeof value === "object") {
      return Object.fromEntries(
        Object.entries(value).map(([name, item]) => [
          name,
          // Work on files says what it does in its text. In other answers that's from a file.
          name === "text" && "is_done" in value
            ? translate(String(item), messages)
            : walk(item, name),
        ])
      )
    }
    return value
  }
  return walk(answer) as T
}

export async function backendMessages(
  language: Language
): Promise<Messages | undefined> {
  return language === "en" ? undefined : (await FILES[language]()).default
}
