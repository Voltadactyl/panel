"use client"

import { useState, useSyncExternalStore } from "react"

import { removeSchedule, saveSchedule } from "@/app/actions"
import {
  ActionForm,
  Choice,
  Field,
  SelectField,
} from "@/components/action-form"
import { LocalTime } from "@/components/local-time"
import { RemoveButton } from "@/components/remove-button"
import { type Draft, newStep, ScheduleSteps } from "@/components/schedule-steps"
import { Button } from "@/components/ui/button"
import type { Schedule, Step } from "@/lib/api"
import { describeCron, describeStep, fromCron, WEEKDAYS } from "@/lib/schedule"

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
  const choices: Step["action"][] = [
    ...(permissions.includes("power")
      ? (["restart", "start", "stop"] as const)
      : []),
    ...(permissions.includes("backups") ? (["backup"] as const) : []),
    ...(isGame && permissions.includes("console")
      ? (["command"] as const)
      : []),
  ]
  const [editing, setEditing] = useState<number>()

  return (
    <section>
      <h2 className="text-xl font-bold">Schedules</h2>
      <p className="mt-1 mb-6 max-w-xl text-muted-foreground">
        The panel does these by itself. Anything it misses while it&apos;s off
        is skipped.
      </p>
      {schedules.length > 0 && (
        <ul className="mb-10 border-t">
          {schedules.map((schedule) => (
            <li key={schedule.id} className="border-b py-4">
              {editing === schedule.id ? (
                <ScheduleForm
                  id={id}
                  schedule={schedule}
                  choices={choices}
                  onDone={() => setEditing(undefined)}
                />
              ) : (
                <div className="flex items-start justify-between gap-4">
                  <Summary schedule={schedule} />
                  <div className="flex shrink-0 items-center gap-1">
                    {choices.length > 0 && (
                      <Button
                        variant="outline"
                        aria-label={`Edit ${nameOf(schedule)}`}
                        onClick={() => setEditing(schedule.id)}
                      >
                        Edit
                      </Button>
                    )}
                    <RemoveButton
                      name={nameOf(schedule)}
                      action={removeSchedule.bind(null, id, schedule.id)}
                      label="Remove schedule"
                      description="The panel stops doing this by itself."
                    />
                  </div>
                </div>
              )}
            </li>
          ))}
        </ul>
      )}
      {choices.length > 0 && (
        <>
          <h3 className="mb-4 font-bold">Add a schedule</h3>
          <ScheduleForm id={id} choices={choices} />
        </>
      )}
    </section>
  )
}

function nameOf({ cron }: Schedule): string {
  return `the schedule for ${describeCron(cron).replace("Every", "every")}`
}

function Summary({ schedule }: { schedule: Schedule }) {
  const { steps, step: current, last_run_at, last_error } = schedule
  return (
    <div className="min-w-0">
      <p className="font-semibold">
        {describeCron(schedule.cron)}{" "}
        <span className="font-normal text-muted-foreground">
          ({schedule.timezone})
        </span>
      </p>
      {steps.length === 1 ? (
        <p className="mt-1 break-words">{describeStep(steps[0])}</p>
      ) : (
        <ol className="mt-1 list-decimal pl-5 marker:text-muted-foreground">
          {steps.map((step, index) => (
            <li
              key={index}
              aria-current={index === current ? "step" : undefined}
              className={
                index === current ? "font-semibold break-words" : "break-words"
              }
            >
              {describeStep(step)}
            </li>
          ))}
        </ol>
      )}
      <p className="mt-1 text-sm text-muted-foreground">
        {current !== null ? (
          steps.length === 1 ? (
            "Running now"
          ) : (
            `Running now, at step ${current + 1} of ${steps.length}`
          )
        ) : last_run_at ? (
          <>
            Last run <LocalTime at={last_run_at} />
          </>
        ) : (
          "Not run yet"
        )}
        {steps.length > 1 &&
          schedule.keep_going &&
          ". Goes on if a step fails."}
      </p>
      {last_error && (
        <p className="text-sm break-words text-destructive">
          {current === null ? "The last run failed" : "Failed so far"}:{" "}
          {last_error}
        </p>
      )}
    </div>
  )
}

/** Adds a schedule, or changes the given one. */
function ScheduleForm({
  id,
  schedule,
  choices,
  onDone,
}: {
  id: number
  schedule?: Schedule
  choices: Step["action"][]
  onDone?: () => void
}) {
  const initial = schedule ? fromCron(schedule.cron) : { every: "day" }
  const fresh = (): Draft[] =>
    (schedule?.steps ?? [newStep(choices[0])]).map((step, key) => ({
      key,
      step,
    }))
  const [drafts, setDrafts] = useState(fresh)
  // React empties a form after it's sent, so the steps have to be filled in again.
  const [round, setRound] = useState(0)
  const [every, setEvery] = useState(initial.every)
  const own = useSyncExternalStore(
    never,
    () => Intl.DateTimeFormat().resolvedOptions().timeZone,
    () => "UTC"
  )
  const timezone = schedule?.timezone ?? own

  return (
    <ActionForm
      action={async (form) => {
        const steps = drafts.map(({ step }) => step)
        const state = await saveSchedule(id, schedule?.id ?? null, steps, form)
        setRound((round) => round + 1)
        return state
      }}
      submitLabel={schedule ? "Save schedule" : "Add schedule"}
      savedMessage="Added"
      onSuccess={() => {
        // The form itself also goes back to these.
        setDrafts(fresh())
        setEvery(initial.every)
        onDone?.()
      }}
      onCancel={onDone}
      className="max-w-xl"
    >
      <input type="hidden" name="timezone" value={timezone} />
      <ScheduleSteps
        key={round}
        drafts={drafts}
        choices={choices}
        onChange={setDrafts}
      />
      {drafts.length > 1 && (
        <Choice
          type="checkbox"
          name="keep_going"
          value="on"
          label="Go on if a step fails"
          hint="Otherwise the steps after it are skipped."
          defaultChecked={schedule?.keep_going}
        />
      )}
      <SelectField
        label="When"
        name="every"
        defaultValue={initial.every}
        onChange={setEvery}
      >
        <option value="hour">Every hour</option>
        <option value="day">Every day</option>
        <option value="week">Every week</option>
        <option value="custom">Other times</option>
      </SelectField>
      {every === "week" && (
        <SelectField
          label="Day"
          name="weekday"
          defaultValue={initial.weekday ?? "1"}
        >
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
          defaultValue={initial.time ?? "04:00"}
          hint={
            schedule
              ? `In the time zone ${timezone}`
              : `In your time zone, ${timezone}`
          }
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
          defaultValue={initial.cron}
          hint={`Minute, hour, day, month and weekday, in the time zone ${timezone}`}
        />
      )}
    </ActionForm>
  )
}
