"use client"

import { useTranslate } from "@tolgee/react"
import "@xterm/xterm/css/xterm.css"

import { useEffect, useEffectEvent, useRef, useState } from "react"

import { openTerminal } from "@/app/actions"
import { Button } from "@/components/ui/button"
import { message } from "@/lib/i18n"

const THEME = {
  background: "#1c1a16",
  foreground: "#f0ecdf",
  cursor: "#f0673b",
  cursorAccent: "#1c1a16",
  selectionBackground: "#5a5141",
}

/** A shell inside a service's container, or the live output of the service itself. */
export function Terminal({
  id,
  name,
  part,
  follows = false,
  extra,
}: {
  id: number
  name: string
  /** One of the containers of a Compose file, instead of the main one. */
  part?: string
  /** Only shows the output of the service. */
  follows?: boolean
  /** Something to add to the output. Each new object is added once. */
  extra?: { text: string }
}) {
  const { t } = useTranslate()

  const box = useRef<HTMLDivElement>(null)
  const current = useRef<{ write: (text: string) => void }>(null)
  const [attempt, setAttempt] = useState(0)
  const [ended, setEnded] = useState<string>()

  // A change of language must not connect again.
  const translated = useEffectEvent((text: string) => t(text))

  useEffect(() => {
    let cancelled = false
    let close = () => {}

    async function connect(element: HTMLElement) {
      const [{ Terminal }, { FitAddon }, access] = await Promise.all([
        import("@xterm/xterm"),
        import("@xterm/addon-fit"),
        openTerminal(id),
      ])
      if (cancelled) return
      if (!access.ticket) {
        setEnded(
          access.error ?? translated(message("Couldn't open the terminal."))
        )
        return
      }

      const terminal = new Terminal({
        theme: THEME,
        fontSize: 14,
        cursorBlink: !follows,
        screenReaderMode: true,
        disableStdin: follows,
        convertEol: follows,
        scrollback: follows ? 5000 : 1000,
      })
      const fit = new FitAddon()
      terminal.loadAddon(fit)
      terminal.open(element)
      fit.fit()

      const scheme = location.protocol === "https:" ? "wss" : "ws"
      const socket = new WebSocket(`${scheme}://${location.host}/terminal`)
      socket.binaryType = "arraybuffer"
      const encoder = new TextEncoder()
      const size = () => ({ cols: terminal.cols, rows: terminal.rows })
      const send = (data: string | Uint8Array<ArrayBuffer>) => {
        if (socket.readyState === WebSocket.OPEN) socket.send(data)
      }

      socket.onopen = () => {
        send(
          JSON.stringify({
            ticket: access.ticket,
            part,
            ...(!follows && size()),
          })
        )
        if (!follows) terminal.focus()
      }
      socket.onmessage = ({ data }) => terminal.write(new Uint8Array(data))
      socket.onclose = () => {
        if (!cancelled)
          setEnded(
            follows
              ? translated(message("The connection was lost."))
              : translated(message("The terminal was closed."))
          )
      }
      if (follows) {
        // Hides the cursor, because there's nothing to type here.
        terminal.write("\x1b[?25l")
        current.current = terminal
      } else {
        terminal.onData((data) => send(encoder.encode(data)))
        terminal.onResize(() => send(JSON.stringify(size())))
      }
      const observer = new ResizeObserver(() => fit.fit())
      observer.observe(element)

      close = () => {
        observer.disconnect()
        socket.close()
        terminal.dispose()
      }
    }

    if (box.current) {
      connect(box.current).catch(() => {
        if (cancelled) return
        setEnded(translated(message("Couldn't open the terminal.")))
      })
    }
    return () => {
      cancelled = true
      close()
    }
  }, [id, part, attempt, follows])

  useEffect(() => {
    if (extra) current.current?.write(extra.text)
  }, [extra])

  return (
    <div className="overflow-hidden bg-ink p-4">
      <div
        ref={box}
        role="group"
        aria-label={
          follows
            ? t("Output of {name}", { name })
            : t("Terminal in {name}", { name })
        }
        className="h-96"
      />
      {ended && (
        <div className="mt-4 flex items-center justify-between gap-4 border-t border-bone/25 pt-4 text-bone">
          <p role="status">{ended}</p>
          <Button
            onClick={() => {
              setEnded(undefined)
              setAttempt(attempt + 1)
            }}
          >
            {t("Open again")}
          </Button>
        </div>
      )}
    </div>
  )
}
