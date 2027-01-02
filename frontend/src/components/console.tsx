"use client"

import { useTranslate } from "@tolgee/react"
import { message } from "@/lib/i18n"
import { ComputerTerminal01Icon, File01Icon } from "@hugeicons/core-free-icons"
import { useRef, useState } from "react"

import { sendCommand } from "@/app/actions"
import { Icon } from "@/components/icon"
import { Terminal } from "@/components/terminal"
import { Button } from "@/components/ui/button"
import { Input } from "@/components/ui/input"
import { cn } from "@/lib/utils"

const VIEWS = [
  { id: "output", label: message("Output"), icon: File01Icon },
  { id: "shell", label: message("Shell"), icon: ComputerTerminal01Icon },
] as const

/** A service's live output with a box for a game's commands, and a shell inside its container. */
export function Console({
  id,
  name,
  parts = [],
  isGame,
  isRunning,
  canOpenShell = true,
}: {
  id: number
  name: string
  /** The containers of a Compose file, with the main one first. */
  parts?: { name: string; state: string }[]
  isGame: boolean
  isRunning: boolean
  canOpenShell?: boolean
}) {
  const { t } = useTranslate()

  const [view, setView] = useState<"output" | "shell">("output")
  /** Stays open while you look at the output, and only starts once you want it. */
  const [hasShell, setHasShell] = useState(false)
  const [part, setPart] = useState(parts[0]?.name)
  const isPartRunning =
    isRunning ||
    parts.some(({ name, state }) => name === part && state === "running")
  const [extra, setExtra] = useState<{ text: string }>()
  const [command, setCommand] = useState("")
  const [error, setError] = useState<string>()
  const [pending, setPending] = useState(false)
  /** Earlier commands, with the newest first, and which one is shown. */
  const history = useRef<string[]>([])
  const shown = useRef(-1)

  async function submit(event: React.FormEvent) {
    event.preventDefault()
    const text = command.trim()
    if (!text || pending) return
    setPending(true)
    const { answer, error } = await sendCommand(id, text)
    setPending(false)
    setError(error)
    if (error) return
    history.current = [text, ...history.current.slice(0, 49)]
    shown.current = -1
    setCommand("")
    setExtra({ text: `> ${text}\n${answer ? `${answer.trimEnd()}\n` : ""}` })
  }

  function recall(event: React.KeyboardEvent) {
    const step = { ArrowUp: 1, ArrowDown: -1 }[event.key]
    if (!step) return
    const next = shown.current + step
    if (next < -1 || next >= history.current.length) return
    event.preventDefault()
    shown.current = next
    setCommand(history.current[next] ?? "")
  }

  return (
    <>
      <div className="overflow-hidden rounded-md bg-ink">
        <div
          role="group"
          aria-label={t("Show")}
          className="flex border-b border-bone/20 px-2"
        >
          {VIEWS.filter(({ id }) => canOpenShell || id !== "shell").map(
            ({ id, label, icon }) => (
              <button
                key={id}
                type="button"
                aria-pressed={view === id}
                onClick={() => {
                  setView(id)
                  if (id === "shell") setHasShell(true)
                }}
                className={cn(
                  "flex h-11 items-center gap-2 border-y-3 border-transparent px-3 text-sm font-medium text-bone/70 outline-none hover:text-bone focus-visible:ring-3 focus-visible:ring-bone focus-visible:ring-inset",
                  view === id && "border-b-[#f0673b] text-bone"
                )}
              >
                <Icon icon={icon} className="size-4.5" />
                {t(label)}
              </button>
            )
          )}
          {parts.length > 1 && (
            <select
              aria-label={t("Container")}
              value={part}
              onChange={({ target }) => setPart(target.value)}
              className="my-1.5 ml-auto max-w-1/2 rounded-md bg-ink px-2 text-sm text-bone outline-none focus-visible:ring-3 focus-visible:ring-bone"
            >
              {parts.map(({ name }) => (
                <option key={name}>{name}</option>
              ))}
            </select>
          )}
        </div>
        <div className={cn(view !== "output" && "hidden")}>
          <Terminal
            key={part}
            id={id}
            name={part ?? name}
            part={part}
            follows
            extra={extra}
          />
        </div>
        {hasShell && isPartRunning && (
          <div className={cn(view !== "shell" && "hidden")}>
            <Terminal key={part} id={id} name={part ?? name} part={part} />
          </div>
        )}
        {view === "shell" && !isPartRunning && (
          <p className="flex h-104 items-center justify-center p-4 text-bone/70">
            {t("Start the service to open a shell in it.")}
          </p>
        )}
      </div>
      {isGame && isRunning && view === "output" && (
        <form onSubmit={submit} className="mt-3 flex gap-2">
          <Input
            aria-label={t("Command")}
            value={command}
            onChange={({ target }) => setCommand(target.value)}
            onKeyDown={recall}
            maxLength={1000}
            autoComplete="off"
            autoCapitalize="none"
            spellCheck={false}
            placeholder={t("Type a command, such as list")}
          />
          <Button type="submit" size="lg" disabled={pending}>
            {pending ? t("Sending…") : t("Send")}
          </Button>
        </form>
      )}
      {error && view === "output" && (
        <p role="alert" className="mt-3 text-destructive">
          {error}
        </p>
      )}
    </>
  )
}
