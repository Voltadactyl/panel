"use client"

import { useRef, useState } from "react"

import { sendCommand } from "@/app/actions"
import { Terminal } from "@/components/terminal"
import { Button } from "@/components/ui/button"
import { Input } from "@/components/ui/input"

/** A service's live output, with a box for commands if it's a game. */
export function Console({
  id,
  name,
  takesCommands,
}: {
  id: number
  name: string
  takesCommands: boolean
}) {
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
      <Terminal id={id} name={name} follows extra={extra} />
      {takesCommands && (
        <form onSubmit={submit} className="mt-3 flex gap-2">
          <Input
            aria-label="Command"
            value={command}
            onChange={({ target }) => setCommand(target.value)}
            onKeyDown={recall}
            maxLength={1000}
            autoComplete="off"
            autoCapitalize="none"
            spellCheck={false}
            placeholder="Type a command, such as list"
          />
          <Button type="submit" size="lg" disabled={pending}>
            {pending ? "Sending…" : "Send"}
          </Button>
        </form>
      )}
      {error && (
        <p role="alert" className="mt-3 text-destructive">
          {error}
        </p>
      )}
    </>
  )
}
