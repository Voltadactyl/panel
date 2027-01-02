import { FormatIcu } from "@tolgee/format-icu"
import { Tolgee } from "@tolgee/web"
import { describe, expect, it } from "vitest"

import {
  backendErrors,
  panelTexts,
  readMessages,
} from "../../scripts/messages.mjs"
import { LANGUAGES } from "@/lib/i18n"

type Messages = Record<string, string>

const read = (kind: string, language: string): Messages =>
  readMessages(kind, language)

/** The names and tags in a text. Translations need the same ones. */
function parts(text: string) {
  const names = text.match(/\{\w+(?=[},])/g) ?? []
  const tags = text.match(/<\/?\w+>/g) ?? []
  return [...new Set([...names, ...tags])].sort()
}

it("has every text of the code, run pnpm messages if not", () => {
  expect(Object.keys(read("panel", "en")).sort()).toEqual(panelTexts())
  expect(Object.keys(read("backend", "en"))).toEqual(
    expect.arrayContaining(backendErrors())
  )
})

describe.each(["panel", "backend"])("%s", (kind) => {
  const english = read(kind, "en")
  const others = Object.keys(LANGUAGES).filter((language) => language !== "en")

  it.each(others)("only has texts that fit in %s", (language) => {
    const wrong = Object.entries(read(kind, language)).filter(([key, text]) => {
      // An empty text isn't translated yet, so it shows in English.
      if (!text) return false
      if (!(key in english)) return true
      return String(parts(text)) !== String(parts(english[key]))
    })
    expect(wrong).toEqual([])
  })

  // Texts of the backend aren't shown through Tolgee.
  it.runIf(kind === "panel").each(["en", ...others])(
    "can show every text in %s",
    async (language) => {
      const messages = { ...english, ...read(kind, language) }
      const wrong: string[] = []
      const tolgee = Tolgee()
        .use(FormatIcu())
        .init({
          language,
          staticData: { [language]: messages },
          onFormatError: (_, { key }) => String(wrong.push(key)),
        })
      await tolgee.run()
      for (const [key, text] of Object.entries(messages)) {
        const names = parts(text).filter((part) => part.startsWith("{"))
        const params = names.map((name) => [name.slice(1), 2])
        const tags = (text.match(/<(\w+)>/g) ?? []).map((tag) => [
          tag.slice(1, -1),
          (inside: string) => inside,
        ])
        const shown = tolgee.t(
          key,
          Object.fromEntries([...params, ...tags])
        ) as string | string[]
        if (/[{}]/.test([shown].flat().join(""))) wrong.push(key)
      }
      tolgee.stop()
      expect(wrong).toEqual([])
    }
  )
})
