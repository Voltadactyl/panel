"use client"

import { useState, useSyncExternalStore } from "react"

import { addSchedule, removeSchedule } from "@/app/actions"
import { ActionForm, Field, SelectField } from "@/components/action-form"
import { LocalTime } from "@/components/local-time"
import { RemoveButton } from "@/components/remove-button"
import type { Schedule } from "@/lib/api"
import { describeCron, WEEKDAYS } from "@/lib/schedule"

const ACTIONS = {
  start: "Start",
  stop: "Stop",
  restart: "Restart",
  backup: "Back up",
}
const never = () => () => {}

/** What the panel does with a service by itself, and a form to add something. */
export function Schedules({
  id,
  schedules,
  isGame,
  permissions,
}: {
  id: number
  schedules: Schedule[]
  isGame: boolean
  permissions: string[]
}) {
  const choices = [
    ...(permissions.includes("power") ? ["restart", "start", "stop"] : []),
    ...(permissions.includes("backups") ? ["backup"] : []),
    ...(isGame && permissions.includes("console") ? ["command"] : []),
  ]
  const [action, setAction] = useState(choices[0])
  const [every, setEvery] = useState("day")
  const timezone = useSyncExternalStore(
    never,
    () => Intl.DateTimeFormat().resolvedOptions().timeZone,
    () => "UTC"
  )

  return (
    <section>
      <h2 className="text-xl font-bold">Schedules</h2>
      <p className="mt-1 mb-6 max-w-xl text-muted-foreground">
        The panel does these by itself. Anything it misses while it&apos;s off
        is skipped.
      </p>
      {schedules.length > 0 && (
        <ul className="mb-10 border-t">
          {schedules.map((schedule) => {
            const what =
              schedule.command ??
              ACTIONS[schedule.action as keyof typeof ACTIONS]
            return (
              <li
                key={schedule.id}
                className="flex items-center justify-between gap-4 border-b py-3"
              >
                <div className="min-w-0">
                  <p className="font-semibold break-words">
                    {schedule.command !== null && (
                      <span className="font-normal text-muted-foreground">
                        Send{" "}
                      </span>
                    )}
                    {what}
                  </p>
                  <p className="text-sm text-muted-foreground">
                    {describeCron(schedule.cron)} ({schedule.timezone}),{" "}
                    {schedule.last_run_at ? (
                      <>
                        last run <LocalTime at={schedule.last_run_at} />
                      </>
                    ) : (
                      "not run yet"
                    )}
                  </p>
                  {schedule.last_error && (
                    <p className="text-sm break-words text-destructive">
                      The last run failed: {schedule.last_error}
                    </p>
                  )}
                </div>
                <RemoveButton
                  name={what}
                  action={removeSchedule.bind(null, id, schedule.id)}
                  label="Remove schedule"
                  description="The panel stops doing this by itself."
                />
              </li>
            )
          })}
        </ul>
      )}
      {choices.length > 0 && (
        <ActionForm
          action={addSchedule.bind(null, id)}
          submitLabel="Add schedule"
          savedMessage="Added"
          onSuccess={() => {
            // The form itself also goes back to these.
            setAction(choices[0])
            setEvery("day")
          }}
          className="max-w-md"
        >
          <input type="hidden" name="timezone" value={timezone} />
          <SelectField
            label="Do this"
            name="action"
            defaultValue={choices[0]}
            hint={
              action === "backup"
                ? "The panel keeps the newest 7 of these."
                : undefined
            }
            onChange={setAction}
          >
            {choices.map((choice) => (
              <option key={choice} value={choice}>
                {ACTIONS[choice as keyof typeof ACTIONS] ?? "Send a command"}
              </option>
            ))}
          </SelectField>
          {action === "command" && (
            <Field
              label="Command"
              name="command"
              required
              maxLength={1000}
              autoComplete="off"
              autoCapitalize="none"
              spellCheck={false}
              placeholder="say Restarting in 5 minutes"
            />
          )}
          <SelectField
            label="When"
            name="every"
            defaultValue="day"
            onChange={setEvery}
          >
            <option value="hour">Every hour</option>
            <option value="day">Every day</option>
            <option value="week">Every week</option>
            <option value="custom">Other times</option>
          </SelectField>
          {every === "week" && (
            <SelectField label="Day" name="weekday" defaultValue="1">
              {WEEKDAYS.map(({ day, name }) => (
                <option key={day} value={day}>
                  {name}
                </option>
              ))}
            </SelectField>
          )}
          {(every === "day" || every === "week") && (
            <Field
              label="Time"
              name="time"
              type="time"
              required
              defaultValue="04:00"
              hint={`In your time zone, ${timezone}`}
            />
          )}
          {every === "custom" && (
            <Field
              label="Cron"
              name="cron"
              required
              maxLength={200}
              autoComplete="off"
              placeholder="*/30 * * * *"
              hint={`Minute, hour, day, month and weekday, in the time zone ${timezone}`}
            />
          )}
        </ActionForm>
      )}
    </section>
  )
}
