"use client"

import { useEffect } from "react"

/** Goes to the linked part of a page whose content only arrives after the page itself. */
export function ScrollToHash() {
  useEffect(() => {
    const id = window.location.hash.slice(1)
    if (id) document.getElementById(id)?.scrollIntoView()
  }, [])
  return null
}
