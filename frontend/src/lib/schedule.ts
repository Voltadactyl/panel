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
