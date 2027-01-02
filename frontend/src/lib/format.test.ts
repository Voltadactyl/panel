import { expect, test } from "vitest"

import { formatBytes, formatDate, formatTime, formatUptime } from "./format"

test("formats bytes", () => {
  expect(formatBytes(0)).toBe("0 B")
  expect(formatBytes(1536)).toBe("1.5 KB")
  expect(formatBytes(16 * 1024 ** 3)).toBe("16 GB")
})

test("formats uptime", () => {
  expect(formatUptime(59)).toBe("0m")
  expect(formatUptime(3 * 3600 + 120)).toBe("3h 2m")
  expect(formatUptime(2 * 86400 + 3600)).toBe("2d 1h")
})

test("formats dates", () => {
  expect(formatDate(0, "en")).toBe("Jan 1, 1970")
})

test("formats times", () => {
  expect(formatTime(0, "en", "UTC")).toBe("Jan 1, 00:00")
  expect(formatTime(0, "en", "Asia/Tokyo")).toBe("Jan 1, 09:00")
})
