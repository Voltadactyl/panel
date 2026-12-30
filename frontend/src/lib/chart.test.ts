import { expect, test } from "vitest"

import { niceMax, segments } from "./chart"

test("axes end at a round number", () => {
  expect(niceMax(0, "number")).toBe(2)
  expect(niceMax(3, "number")).toBe(4)
  expect(niceMax(101, "number")).toBe(200)
  expect(niceMax(200, "number")).toBe(200)
  expect(niceMax(0, "bytes")).toBe(1024)
  expect(niceMax(700 * 1024 ** 2, "bytes")).toBe(1024 ** 3)
})

test("a line has a gap where the service was stopped", () => {
  expect(segments([null, 1, null, 2, null, null, 3])).toEqual([
    [
      [1, 1],
      [3, 2],
    ],
    [[6, 3]],
  ])
  expect(segments([null, null])).toEqual([])
})
