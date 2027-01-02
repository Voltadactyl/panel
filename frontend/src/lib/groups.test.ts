import { expect, test } from "vitest"

import { byGroup } from "@/lib/groups"

test("eggs without a group come last", () => {
  const eggs = [
    { name: "a", group: null },
    { name: "b", group: "Voice" },
    { name: "c", group: "Minecraft" },
    { name: "d", group: "Voice" },
  ]
  const names = byGroup(eggs).map(([group, eggs]) => [
    group,
    eggs.map(({ name }) => name).join(""),
  ])
  expect(names).toEqual([
    ["Minecraft", "c"],
    ["Voice", "bd"],
    [null, "a"],
  ])
})
