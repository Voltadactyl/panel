import { expect, it } from "vitest"

import { translate, translateAnswer } from "@/lib/backend-messages"
import { preferred, withoutLanguage } from "@/lib/i18n"

const MESSAGES = {
  "The bucket doesn't work: {reason}": "De bucket werkt niet: {reason}",
  "Downloading {name}": "{name} downloaden",
  "Downloading {name}: {percent}% of {size} MB":
    "{name} downloaden: {percent}% van {size} MB",
  "Check the region.": "Controleer de regio.",
  Port: "Poort",
  "Not yet": "",
}

it("picks the language that the browser prefers", () => {
  expect(preferred("nl-NL,nl;q=0.9,en;q=0.8")).toBe("nl")
  expect(preferred("ja,en;q=0.5,fr;q=0.7")).toBe("fr")
  expect(preferred("ja")).toBe("en")
  expect(preferred(null)).toBe("en")
})

it("hides the language in an address", () => {
  expect(withoutLanguage("/nl/admin/nodes")).toBe("/admin/nodes")
  expect(withoutLanguage("/nl")).toBe("/")
  expect(withoutLanguage("/services/3")).toBe("/services/3")
})

it("translates texts with names in them", () => {
  expect(translate("Downloading a.jar: 5% of 20 MB", MESSAGES)).toBe(
    "a.jar downloaden: 5% van 20 MB"
  )
  expect(translate("Downloading a.jar", MESSAGES)).toBe("a.jar downloaden")
  expect(
    translate("The bucket doesn't work: Check the region.", MESSAGES)
  ).toBe("De bucket werkt niet: Controleer de regio.")
  expect(translate("Something else", MESSAGES)).toBe("Something else")
  expect(translate("Not yet", MESSAGES)).toBe("Not yet")
})

it("leaves the names that people gave alone", () => {
  const answer = {
    name: "Port",
    text: "Port",
    error: "Check the region.",
    settings: [{ label: "Port", value: "Port" }],
  }
  expect(translateAnswer(answer, MESSAGES)).toEqual({
    name: "Port",
    text: "Port",
    error: "Controleer de regio.",
    settings: [{ label: "Poort", value: "Port" }],
  })
})
