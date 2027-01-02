"use client"

import { useTranslate } from "@tolgee/react"
import { useLayoutEffect, useRef } from "react"

/** A service's latest output. Stays at the bottom unless you scroll up. */
export function Logs({ text, label }: { text: string; label?: string }) {
  const { t } = useTranslate()

  const box = useRef<HTMLPreElement>(null)
  const following = useRef(true)

  useLayoutEffect(() => {
    if (box.current && following.current) {
      box.current.scrollTop = box.current.scrollHeight
    }
  }, [text])

  return (
    <pre
      ref={box}
      tabIndex={0}
      aria-label={label ?? t("Logs")}
      onScroll={({
        currentTarget: { scrollHeight, scrollTop, clientHeight },
      }) => {
        following.current = scrollHeight - scrollTop - clientHeight < 24
      }}
      className="max-h-80 overflow-auto rounded-md bg-muted p-4 text-xs leading-relaxed break-all whitespace-pre-wrap outline-none focus-visible:ring-3 focus-visible:ring-ring/50"
    >
      {text}
    </pre>
  )
}
