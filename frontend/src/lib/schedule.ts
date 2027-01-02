import type { Step } from "@/lib/api"
import { message, type Translate } from "@/lib/i18n"

const DAYS = [
  message("Sunday"),
  message("Monday"),
  message("Tuesday"),
  message("Wednesday"),
  message("Thursday"),
  message("Friday"),
  message("Saturday"),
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

/** Once a day or once a week. */
const SIMPLE = /^(\d{1,2}) (\d{1,2}) \* \* (\*|[0-7])$/

/** Says when something runs, or shows the cron fields if they're more complicated. */
export function describeCron(cron: string, t: Translate): string {
  if (cron === "0 * * * *") return t("Every hour")
  const match = SIMPLE.exec(cron)
  if (!match) return cron
  const [, minute, hour, day] = match
  const time = `${hour.padStart(2, "0")}:${minute.padStart(2, "0")}`
  return day === "*"
    ? t("Every day at {time}", { time })
    : t("Every {day} at {time}", { day: t(DAYS[Number(day) % 7]), time })
}

/** What to fill in to get these cron fields. */
export function fromCron(cron: string): {
  every: string
  time?: string
  weekday?: string
  cron?: string
} {
  const [minute, hour, , , day] = cron.split(" ")
  const isSimple = SIMPLE.test(cron)
  const time = `${hour?.padStart(2, "0")}:${minute?.padStart(2, "0")}`
  if (cron === "0 * * * *") return { every: "hour" }
  if (!isSimple) return { every: "custom", cron }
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
export function describeStep(step: Step, t: Translate): string {
  switch (step.action) {
    case "start":
      return t("Start")
    case "stop":
      return t("Stop")
    case "restart":
      return t("Restart")
    case "backup":
      return t("Back up")
    case "command":
      return t("Send {command}", { command: step.command })
    case "wait": {
      const { amount, unit } = splitWait(step.seconds)
      if (unit === "hour") {
        return t("{amount, plural, one {Wait # hour} other {Wait # hours}}", {
          amount,
        })
      }
      if (unit === "minute") {
        return t(
          "{amount, plural, one {Wait # minute} other {Wait # minutes}}",
          { amount }
        )
      }
      return t("{amount, plural, one {Wait # second} other {Wait # seconds}}", {
        amount,
      })
    }
  }
}
