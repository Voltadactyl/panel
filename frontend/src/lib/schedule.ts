import type { Step } from "@/lib/api"

const DAYS = [
  "Sunday",
  "Monday",
  "Tuesday",
  "Wednesday",
  "Thursday",
  "Friday",
  "Saturday",
]

/** The days with their cron number, starting on Monday. */
export const WEEKDAYS = [1, 2, 3, 4, 5, 6, 0].map((day) => ({
  day,
  name: DAYS[day],
}))

/** Turns what was chosen in the form into five cron fields. */
export function toCron(values: Record<string, string>): string {
  const [hour, minute] = (values.time ?? "").split(":").map(Number)
  switch (values.every) {
    case "hour":
      return "0 * * * *"
    case "day":
      return `${minute} ${hour} * * *`
    case "week":
      return `${minute} ${hour} * * ${values.weekday}`
    default:
      return values.cron ?? ""
  }
}

/** Says when something runs, or shows the cron fields if they're more complicated. */
export function describeCron(cron: string): string {
  if (cron === "0 * * * *") return "Every hour"
  const match = /^(\d{1,2}) (\d{1,2}) \* \* (\*|[0-7])$/.exec(cron)
  if (!match) return cron
  const [, minute, hour, day] = match
  const time = `${hour.padStart(2, "0")}:${minute.padStart(2, "0")}`
  return day === "*"
    ? `Every day at ${time}`
    : `Every ${DAYS[Number(day) % 7]} at ${time}`
}

/** What to fill in to get these cron fields. */
export function fromCron(cron: string): {
  every: string
  time?: string
  weekday?: string
  cron?: string
} {
  const [minute, hour, , , day] = cron.split(" ")
  const text = describeCron(cron)
  const time = `${hour?.padStart(2, "0")}:${minute?.padStart(2, "0")}`
  if (cron === "0 * * * *") return { every: "hour" }
  if (text === cron) return { every: "custom", cron }
  return day === "*"
    ? { every: "day", time }
    : { every: "week", time, weekday: String(Number(day) % 7) }
}

const UNITS = [
  { unit: "hour", size: 3600 },
  { unit: "minute", size: 60 },
  { unit: "second", size: 1 },
]

/** Splits seconds into the largest unit that fits, such as 5 times 60. */
export function splitWait(seconds: number) {
  const { unit, size } =
    UNITS.find(({ size }) => seconds >= size && seconds % size === 0) ??
    UNITS[2]
  return { amount: seconds / size, unit, size }
}

/** Says what a step does, such as "Wait 5 minutes". */
export function describeStep(step: Step): string {
  switch (step.action) {
    case "start":
      return "Start"
    case "stop":
      return "Stop"
    case "restart":
      return "Restart"
    case "backup":
      return "Back up"
    case "command":
      return `Send ${step.command}`
    case "wait": {
      const { amount, unit } = splitWait(step.seconds)
      return `Wait ${amount} ${unit}${amount === 1 ? "" : "s"}`
    }
  }
}
