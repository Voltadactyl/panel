import { expect, test } from "vitest"

import { describeCron, toCron } from "./schedule"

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
  }
})
