"use client"

import "@xterm/xterm/css/xterm.css"

import { useEffect, useRef, useState } from "react"

import { openTerminal } from "@/app/actions"
import { Button } from "@/components/ui/button"

const THEME = {
  background: "#1c1a16",
  foreground: "#f0ecdf",
  cursor: "#f0673b",
  cursorAccent: "#1c1a16",
  selectionBackground: "#5a5141",
}

/** A shell inside a service's container. */
export function Terminal({ id, name }: { id: number; name: string }) {
  const box = useRef<HTMLDivElement>(null)
  const [attempt, setAttempt] = useState(0)
  const [ended, setEnded] = useState<string>()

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
        setEnded(access.error ?? "Couldn't open the terminal.")
        return
      }

      const terminal = new Terminal({
        theme: THEME,
        fontSize: 14,
        cursorBlink: true,
        screenReaderMode: true,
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
        send(JSON.stringify({ ticket: access.ticket, ...size() }))
        terminal.focus()
      }
      socket.onmessage = ({ data }) => terminal.write(new Uint8Array(data))
      socket.onclose = () => {
        if (!cancelled) setEnded("The terminal was closed.")
      }
      terminal.onData((data) => send(encoder.encode(data)))
      terminal.onResize(() => send(JSON.stringify(size())))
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
        if (!cancelled) setEnded("Couldn't open the terminal.")
      })
    }
    return () => {
      cancelled = true
      close()
    }
  }, [id, attempt])

  return (
    <div className="overflow-hidden rounded-md bg-ink p-4">
      <div
        ref={box}
        role="group"
        aria-label={`Terminal in ${name}`}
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
            Open again
          </Button>
        </div>
      )}
    </div>
  )
}
