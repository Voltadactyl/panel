"use client"

import { useTranslate } from "@tolgee/react"
import { Field } from "@/components/action-form"

/** For a code from an email or an app. */
export function CodeField({
  hint,
  maxLength = 8,
  ...props
}: {
  hint?: string
  maxLength?: number
  autoFocus?: boolean
}) {
  const { t } = useTranslate()

  return (
    <Field
      label={t("Code")}
      name="code"
      required
      inputMode={maxLength > 8 ? undefined : "numeric"}
      autoComplete="one-time-code"
      autoCapitalize="none"
      spellCheck={false}
      maxLength={maxLength}
      hint={hint}
      className={
        maxLength > 8
          ? "tracking-wider tabular-nums"
          : "w-40 tracking-widest tabular-nums"
      }
      {...props}
    />
  )
}
