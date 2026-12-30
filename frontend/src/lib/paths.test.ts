import { expect, test } from "vitest"

import { join, parent, trail } from "./paths"

test("join adds to a folder, unless it's a full path", () => {
  expect(join("/data", "a.txt")).toBe("/data/a.txt")
  expect(join("/data/", "plugins/a.txt")).toBe("/data/plugins/a.txt")
  expect(join("/data", "/data/b.txt")).toBe("/data/b.txt")
})

test("parent goes up one folder", () => {
  expect(parent("/data/plugins")).toBe("/data")
  expect(parent("/data")).toBe("/")
})

test("trail starts at the data folder", () => {
  expect(trail("/var/lib/app/a/b", ["/var", "/var/lib/app"])).toEqual([
    { name: "/var/lib/app", path: "/var/lib/app" },
    { name: "a", path: "/var/lib/app/a" },
    { name: "b", path: "/var/lib/app/a/b" },
  ])
  expect(trail("/data", ["/data"])).toEqual([{ name: "/data", path: "/data" }])
})
