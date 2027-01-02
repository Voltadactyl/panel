"use client"

import type { Translate } from "@/lib/i18n"
import { useTranslate } from "@tolgee/react"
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
  const { t } = useTranslate()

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
      <h2 className="text-xl font-bold">{t("Schedules")}</h2>
      <p className="mt-1 mb-6 max-w-xl text-muted-foreground">
        {t(
          "The panel does these by itself. Anything it misses while it's off is skipped."
        )}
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
                        aria-label={t("Edit {schedule}", {
                          schedule: nameOf(schedule, t),
                        })}
                        onClick={() => setEditing(schedule.id)}
                      >
                        {t("Edit")}
                      </Button>
                    )}
                    <RemoveButton
                      name={nameOf(schedule, t)}
                      action={removeSchedule.bind(null, id, schedule.id)}
                      label={t("Remove schedule")}
                      description={t("The panel stops doing this by itself.")}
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
          <h3 className="mb-4 font-bold">{t("Add a schedule")}</h3>
          <ScheduleForm id={id} choices={choices} />
        </>
      )}
    </section>
  )
}

function nameOf({ cron }: Schedule, t: Translate): string {
  return t("the schedule “{times}”", { times: describeCron(cron, t) })
}

function Summary({ schedule }: { schedule: Schedule }) {
  const { t } = useTranslate()

  const { steps, step: current, last_run_at, last_error } = schedule
  return (
    <div className="min-w-0">
      <p className="font-semibold">
        {describeCron(schedule.cron, t)}{" "}
        <span className="font-normal text-muted-foreground">
          ({schedule.timezone})
        </span>
      </p>
      {steps.length === 1 ? (
        <p className="mt-1 break-words">{describeStep(steps[0], t)}</p>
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
              {describeStep(step, t)}
            </li>
          ))}
        </ol>
      )}
      <p className="mt-1 text-sm text-muted-foreground">
        {current !== null ? (
          steps.length === 1 ? (
            t("Running now")
          ) : (
            t("Running now, at step {value} of {length}", {
              value: current + 1,
              length: steps.length,
            })
          )
        ) : last_run_at ? (
          <>
            {t("Last run")} <LocalTime at={last_run_at} />
          </>
        ) : (
          t("Not run yet")
        )}
        {steps.length > 1 &&
          schedule.keep_going &&
          t(". Goes on if a step fails.")}
      </p>
      {last_error && (
        <p className="text-sm break-words text-destructive">
          {current === null ? t("The last run failed") : t("Failed so far")}:{" "}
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
  const { t } = useTranslate()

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
      submitLabel={schedule ? t("Save schedule") : t("Add schedule")}
      savedMessage={t("Added")}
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
          label={t("Go on if a step fails")}
          hint={t("Otherwise the steps after it are skipped.")}
          defaultChecked={schedule?.keep_going}
        />
      )}
      <SelectField
        label={t("When")}
        name="every"
        defaultValue={initial.every}
        onChange={setEvery}
      >
        <option value="hour">{t("Every hour")}</option>
        <option value="day">{t("Every day")}</option>
        <option value="week">{t("Every week")}</option>
        <option value="custom">{t("Other times")}</option>
      </SelectField>
      {every === "week" && (
        <SelectField
          label={t("Day")}
          name="weekday"
          defaultValue={initial.weekday ?? "1"}
        >
          {WEEKDAYS.map(({ day, name }) => (
            <option key={day} value={day}>
              {t(name)}
            </option>
          ))}
        </SelectField>
      )}
      {(every === "day" || every === "week") && (
        <Field
          label={t("Time")}
          name="time"
          type="time"
          required
          defaultValue={initial.time ?? "04:00"}
          hint={
            schedule
              ? t("In the time zone {timezone}", { timezone })
              : t("In your time zone, {timezone}", { timezone })
          }
        />
      )}
      {every === "custom" && (
        <Field
          label={t("Cron")}
          name="cron"
          required
          maxLength={200}
          autoComplete="off"
          placeholder="*/30 * * * *"
          defaultValue={initial.cron}
          hint={t(
            "Minute, hour, day, month and weekday, in the time zone {timezone}",
            { timezone }
          )}
        />
      )}
    </ActionForm>
  )
}
