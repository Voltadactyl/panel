"use client"

import { useTranslate } from "@tolgee/react"
import { useEffect, useEffectEvent, useRef, useState } from "react"
import { useFormStatus } from "react-dom"

import type { Captcha as Settings } from "@/lib/api"
import { message } from "@/lib/i18n"

/** All three providers work the same way. */
type Widgets = {
  render: (
    element: HTMLElement,
    options: Record<string, unknown>
  ) => string | number
  reset: (id: string | number) => void
}

const PROVIDERS = {
  turnstile: {
    script: "https://challenges.cloudflare.com/turnstile/v0/api.js",
    global: "turnstile",
  },
  hcaptcha: { script: "https://js.hcaptcha.com/1/api.js", global: "hcaptcha" },
  recaptcha: {
    script: "https://www.google.com/recaptcha/api.js",
    global: "grecaptcha",
  },
}

const loading: Partial<Record<Settings["provider"], Promise<Widgets>>> = {}

function load(provider: Settings["provider"]): Promise<Widgets> {
  loading[provider] ??= new Promise((resolve, reject) => {
    const { script, global } = PROVIDERS[provider]
    const globals = window as unknown as Record<string, unknown>
    const ready = `voltadactyl_${provider}`
    globals[ready] = () => resolve(globals[global] as Widgets)
    const element = document.createElement("script")
    element.src = `${script}?render=explicit&onload=${ready}`
    element.async = true
    element.onerror = () => {
      element.remove()
      delete loading[provider]
      reject()
    }
    document.head.append(element)
  })
  return loading[provider]
}

/** Proves that a person is filling in the form around it. */
export function Captcha({ provider, site_key }: Settings) {
  const { t } = useTranslate()

  const place = useRef<HTMLDivElement>(null)
  const reset = useRef<() => void>(undefined)
  const [answer, setAnswer] = useState("")
  const [error, setError] = useState<string>()
  const { pending } = useFormStatus()
  // A change of language must not load it again.
  const translated = useEffectEvent((text: string) => t(text))

  useEffect(() => {
    // Gets its own element, because a used one can't be used again.
    const element = document.createElement("div")
    place.current?.append(element)
    let gone = false
    load(provider)
      .then((widgets) => {
        if (gone) return
        const id = widgets.render(element, {
          sitekey: site_key,
          callback: (text: string) => {
            setAnswer(text)
            setError(undefined)
          },
          "expired-callback": () => setAnswer(""),
          "error-callback": () =>
            setError(
              translated(
                message("The captcha doesn't work here. Check its site key.")
              )
            ),
        })
        reset.current = () => widgets.reset(id)
      })
      .catch(() => {
        if (!gone) {
          setError(translated(message("The captcha couldn't be loaded.")))
        }
      })
    return () => {
      gone = true
      reset.current = undefined
      element.remove()
    }
  }, [provider, site_key])

  // An answer only works once.
  const wasPending = useRef(false)
  useEffect(() => {
    if (wasPending.current && !pending) {
      setAnswer("")
      reset.current?.()
    }
    wasPending.current = pending
  }, [pending])

  return (
    <div>
      <div ref={place} className="min-h-[65px]" />
      <input type="hidden" name="captcha" value={answer} />
      {error && (
        <p role="alert" className="mt-2 text-sm text-destructive">
          {error}
        </p>
      )}
    </div>
  )
}
