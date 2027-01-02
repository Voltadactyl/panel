import { expect, test } from "vitest"

import { findSettings } from "./settings"

const titles = (query: string, isAdmin = true) =>
  findSettings(query, isAdmin, (text) => text).map(({ title }) => title)

test("settings are found by their title and by other words", () => {
  expect(titles("2fa")).toEqual(["Two-factor login"])
  expect(titles("Two factor")).toEqual(["Two-factor login"])
  expect(titles("avatar")).toEqual(["Profile picture"])
  expect(titles("nothing like this")).toEqual([])
})

test("settings with it in their title come first", () => {
  expect(titles("email")).toEqual(["Email address", "Mail server"])
})

test("only admins find what only they can change", () => {
  expect(titles("captcha")).toEqual(["Captcha"])
  expect(titles("captcha", false)).toEqual([])
  expect(titles("", false)).not.toContain("API keys")
})
