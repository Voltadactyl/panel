"use client"

import { useTranslate } from "@tolgee/react"
import { message } from "@/lib/i18n"
import {
  Add01Icon,
  ArrowDown01Icon,
  ArrowUp01Icon,
  Cancel01Icon,
} from "@hugeicons/core-free-icons"

import { useState } from "react"

import { Icon } from "@/components/icon"
import { Button } from "@/components/ui/button"
import { Input } from "@/components/ui/input"
import type { Step } from "@/lib/api"
import { splitWait } from "@/lib/schedule"

/** A step in the form. Its key stays the same when it moves. */
export type Draft = { key: number; step: Step }

const LABELS: Record<Step["action"], string> = {
  restart: message("Restart"),
  start: message("Start"),
  stop: message("Stop"),
  backup: message("Back up"),
  command: message("Send a command"),
  wait: message("Wait"),
}
const MOST = 20
const SELECT =
  "h-8 min-w-0 rounded-lg border border-input bg-background px-2 text-base outline-none focus-visible:border-ring focus-visible:ring-3 focus-visible:ring-ring/50 md:text-sm"

export function newStep(action: Step["action"]): Step {
  if (action === "command") return { action, command: "" }
  if (action === "wait") return { action, seconds: 300 }
  return { action }
}

/** A list of steps that can be changed, added to and put in another order. */
export function ScheduleSteps({
  drafts,
  choices,
  onChange,
}: {
  drafts: Draft[]
  /** What this account may do. */
  choices: Step["action"][]
  onChange: (drafts: Draft[]) => void
}) {
  const { t } = useTranslate()

  function set(index: number, step: Step) {
    onChange(
      drafts.map((draft, at) => (at === index ? { ...draft, step } : draft))
    )
  }

  function move(index: number, by: number) {
    const next = [...drafts]
    const [draft] = next.splice(index, 1)
    next.splice(index + by, 0, draft)
    onChange(next)
  }

  function add() {
    const key = Math.max(0, ...drafts.map((draft) => draft.key)) + 1
    // Between two things there's often a wait.
    const last = drafts.at(-1)?.step.action
    const action = last === "wait" ? choices[0] : "wait"
    onChange([...drafts, { key, step: newStep(action) }])
  }

  return (
    <fieldset>
      <legend className="mb-2 text-sm font-medium">{t("Do this")}</legend>
      <ol className="grid gap-2">
        {drafts.map(({ key, step }, index) => (
          <li
            key={key}
            className="flex items-start gap-2 rounded-lg border bg-white p-2 dark:bg-card"
          >
            {drafts.length > 1 && (
              <span className="w-5 shrink-0 text-center text-sm leading-8 text-muted-foreground tabular-nums">
                {index + 1}
              </span>
            )}
            <div className="flex min-w-0 flex-1 flex-wrap gap-2">
              <select
                aria-label={t("Step {value}", { value: index + 1 })}
                // Not "value", because sending the form would show the first option again.
                defaultValue={step.action}
                onChange={({ target }) =>
                  set(index, newStep(target.value as Step["action"]))
                }
                className={`${SELECT} w-40`}
              >
                {/* Keeps what someone else chose, even if this account couldn't. */}
                {[...new Set([...choices, "wait" as const, step.action])].map(
                  (action) => (
                    <option key={action} value={action}>
                      {t(LABELS[action])}
                    </option>
                  )
                )}
              </select>
              {step.action === "command" && (
                <Input
                  aria-label={t("Command of step {value}", {
                    value: index + 1,
                  })}
                  value={step.command}
                  onChange={({ target }) =>
                    set(index, { action: "command", command: target.value })
                  }
                  required
                  maxLength={1000}
                  autoComplete="off"
                  autoCapitalize="none"
                  spellCheck={false}
                  placeholder="say Restarting in 5 minutes"
                  className="min-w-48 flex-1"
                />
              )}
              {step.action === "wait" && (
                <Wait
                  label={t("Wait of step {value}", { value: index + 1 })}
                  seconds={step.seconds}
                  onChange={(seconds) =>
                    set(index, { action: "wait", seconds })
                  }
                />
              )}
            </div>
            {drafts.length > 1 && (
              <div className="flex shrink-0">
                <Button
                  type="button"
                  variant="ghost"
                  size="icon"
                  aria-label={t("Move step {value} up", { value: index + 1 })}
                  disabled={index === 0}
                  onClick={() => move(index, -1)}
                >
                  <Icon icon={ArrowUp01Icon} />
                </Button>
                <Button
                  type="button"
                  variant="ghost"
                  size="icon"
                  aria-label={t("Move step {value} down", { value: index + 1 })}
                  disabled={index === drafts.length - 1}
                  onClick={() => move(index, 1)}
                >
                  <Icon icon={ArrowDown01Icon} />
                </Button>
                <Button
                  type="button"
                  variant="ghost"
                  size="icon"
                  aria-label={t("Remove step {value}", { value: index + 1 })}
                  onClick={() =>
                    onChange(drafts.filter((_, at) => at !== index))
                  }
                >
                  <Icon icon={Cancel01Icon} />
                </Button>
              </div>
            )}
          </li>
        ))}
      </ol>
      {drafts.length < MOST && (
        <Button type="button" variant="outline" className="mt-2" onClick={add}>
          <Icon icon={Add01Icon} />
          {t("Add step")}
        </Button>
      )}
      {drafts.some(({ step }) => step.action === "backup") && (
        <p className="mt-2 text-xs text-muted-foreground">
          {t("The panel keeps the newest 7 backups that schedules made.")}
        </p>
      )}
    </fieldset>
  )
}

function Wait({
  label,
  seconds,
  onChange,
}: {
  label: string
  seconds: number
  onChange: (seconds: number) => void
}) {
  const { t } = useTranslate()

  // Not worked out again while typing, or 60 minutes would turn into 1 hour.
  const [{ amount, size }, setWait] = useState(() => {
    const { amount, size } = splitWait(seconds)
    return { amount: String(amount), size }
  })

  function change(next: { amount: string; size: number }) {
    setWait(next)
    onChange(Math.round(Number(next.amount) * next.size))
  }

  return (
    <>
      <Input
        type="number"
        aria-label={label}
        value={amount}
        onChange={({ target }) => change({ amount: target.value, size })}
        required
        min={1}
        max={(24 * 3600) / size}
        className="w-20"
      />
      <select
        aria-label={t("{label}, unit", { label })}
        defaultValue={size}
        onChange={({ target }) =>
          change({ amount, size: Number(target.value) })
        }
        className={SELECT}
      >
        <option value={1}>{t("seconds")}</option>
        <option value={60}>{t("minutes")}</option>
        <option value={3600}>{t("hours")}</option>
      </select>
    </>
  )
}
