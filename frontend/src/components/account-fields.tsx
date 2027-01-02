"use client"

import { useTranslate } from "@tolgee/react"
import { Field } from "@/components/action-form"

export function NameFields({
  firstName,
  lastName,
}: {
  firstName?: string
  lastName?: string
}) {
  const { t } = useTranslate()

  return (
    <div className="grid gap-5 sm:grid-cols-2">
      <Field
        label={t("First name")}
        name="first_name"
        required
        maxLength={60}
        autoComplete="given-name"
        defaultValue={firstName}
      />
      <Field
        label={t("Last name")}
        name="last_name"
        required
        maxLength={60}
        autoComplete="family-name"
        defaultValue={lastName}
      />
    </div>
  )
}

/** Everything a new account needs. */
export function NewAccountFields() {
  const { t } = useTranslate()

  return (
    <>
      <NameFields />
      <Field
        label={t("Email")}
        name="email"
        type="email"
        required
        maxLength={254}
        autoComplete="email"
      />
      <Field
        label={t("Username")}
        name="username"
        required
        maxLength={32}
        autoComplete="username"
        autoCapitalize="none"
        spellCheck={false}
        hint={t("Lowercase letters, numbers, hyphens and underscores")}
      />
      <Field
        label={t("Password")}
        name="password"
        type="password"
        required
        autoComplete="new-password"
        hint={t("At least 12 characters")}
      />
    </>
  )
}
