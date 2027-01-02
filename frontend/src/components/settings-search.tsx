"use client"

import { useTranslate } from "@tolgee/react"
import { Combobox } from "@base-ui/react/combobox"
import { Search01Icon } from "@hugeicons/core-free-icons"
import { useRouter } from "next/navigation"
import { useState } from "react"

import { Icon } from "@/components/icon"
import { Input } from "@/components/ui/input"
import { findSettings, type Setting } from "@/lib/settings"

/** Finds a setting by name and goes there. */
export function SettingsSearch({ isAdmin }: { isAdmin: boolean }) {
  const { t } = useTranslate()

  const router = useRouter()
  const [query, setQuery] = useState("")
  const found = findSettings(query, isAdmin, t)

  return (
    <Combobox.Root<Setting>
      items={found}
      filter={null}
      autoHighlight
      value={null}
      inputValue={query}
      onInputValueChange={setQuery}
      itemToStringLabel={({ title }) => t(title)}
      onValueChange={(setting) => {
        if (!setting) return
        setQuery("")
        router.push(setting.href)
      }}
    >
      <div className="relative w-full sm:w-72">
        <Icon
          icon={Search01Icon}
          className="pointer-events-none absolute top-1/2 left-3 size-4 -translate-y-1/2 text-muted-foreground"
        />
        <Combobox.Input
          render={<Input />}
          aria-label={t("Search settings")}
          placeholder={t("Search settings")}
          className="h-10 bg-white pl-9 dark:bg-input/30"
        />
      </div>
      <Combobox.Portal>
        <Combobox.Positioner sideOffset={6} className="isolate z-50">
          <Combobox.Popup className="max-h-[min(24rem,var(--available-height))] w-(--anchor-width) overflow-y-auto rounded-lg bg-popover p-1.5 text-popover-foreground shadow-md ring-1 ring-foreground/10">
            <Combobox.Empty className="text-sm text-muted-foreground not-empty:px-3 not-empty:py-2">
              {t("No setting like that.")}
            </Combobox.Empty>
            <Combobox.List>
              {(setting: Setting) => (
                <Combobox.Item
                  key={setting.href}
                  value={setting}
                  className="flex cursor-pointer items-baseline justify-between gap-4 rounded-md px-3 py-2 text-sm outline-none select-none data-highlighted:bg-accent data-highlighted:text-accent-foreground"
                >
                  <span className="font-medium">{t(setting.title)}</span>
                  <span className="text-muted-foreground">
                    {t(setting.tab)}
                  </span>
                </Combobox.Item>
              )}
            </Combobox.List>
          </Combobox.Popup>
        </Combobox.Positioner>
      </Combobox.Portal>
    </Combobox.Root>
  )
}
