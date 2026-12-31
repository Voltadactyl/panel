import { expect, test } from "vitest"

import { describeCron, describeStep, fromCron, toCron } from "./schedule"

test("choices become cron fields and back", () => {
  const time = "04:05"
  for (const [values, cron, text] of [
    [{ every: "hour", time }, "0 * * * *", "Every hour"],
    [{ every: "day", time }, "5 4 * * *", "Every day at 04:05"],
    [
      { every: "week", time, weekday: "0" },
      "5 4 * * 0",
      "Every Sunday at 04:05",
    ],
    [{ every: "custom", cron: "*/5 * * * *" }, "*/5 * * * *", "*/5 * * * *"],
  ] as const) {
    expect(toCron(values)).toBe(cron)
    expect(describeCron(cron)).toBe(text)
    expect(toCron(fromCron(cron) as Record<string, string>)).toBe(cron)
  }
})

test("steps say what they do", () => {
  const wait = (seconds: number) => describeStep({ action: "wait", seconds })
  expect(wait(1)).toBe("Wait 1 second")
  expect(wait(90)).toBe("Wait 90 seconds")
  expect(wait(300)).toBe("Wait 5 minutes")
  expect(wait(3600)).toBe("Wait 1 hour")
  expect(describeStep({ action: "command", command: "say hi" })).toBe(
    "Send say hi"
  )
})
