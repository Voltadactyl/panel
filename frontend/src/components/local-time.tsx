"use client"

import { useSyncExternalStore } from "react"

import { formatTime } from "@/lib/format"

const never = () => () => {}

/** A moment in the visitor's own time zone, which the server doesn't know. */
export function LocalTime({ at }: { at: number }) {
  const text = useSyncExternalStore(
    never,
    () => formatTime(at),
    () => formatTime(at, "UTC")
  )

  return <time dateTime={new Date(at * 1000).toISOString()}>{text}</time>
}
