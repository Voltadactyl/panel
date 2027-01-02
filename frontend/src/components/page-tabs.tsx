"use client"

import { useShownPath } from "@/lib/use-language"
import { useTranslate } from "@tolgee/react"
import { message } from "@/lib/i18n"
import {
  Activity01Icon,
  ArchiveIcon,
  ArrowDown01Icon,
  ChartLineData01Icon,
  Clock01Icon,
  CloudServerIcon,
  ComputerTerminal01Icon,
  ContainerIcon,
  DatabaseIcon,
  Folder01Icon,
  GameController03Icon,
  Globe02Icon,
  HardDriveIcon,
  Layers01Icon,
  PuzzleIcon,
  Key01Icon,
  LockPasswordIcon,
  Mail01Icon,
  SecurityCheckIcon,
  Settings02Icon,
  SystemUpdate01Icon,
  UserCircleIcon,
  UserMultipleIcon,
  Wrench01Icon,
} from "@hugeicons/core-free-icons"
import type { IconSvgElement } from "@hugeicons/react"
import Link from "next/link"

import { useEffect, useRef } from "react"

import { Icon } from "@/components/icon"
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu"
import type { Permission, ServiceDetails } from "@/lib/api"
import { cn } from "@/lib/utils"

type Tab = {
  path: string
  label: string
  icon: IconSvgElement
  /** What someone needs to be allowed to do. */
  need?: Permission | "admin"
  /** Goes in the "More" menu if there are too many tabs. */
  extra?: boolean
}

/** How many tabs fit next to each other on a normal screen. */
const MOST = 9

const SERVICE_TABS: Tab[] = [
  {
    path: "",
    label: message("Console"),
    icon: ComputerTerminal01Icon,
    need: "console",
  },
  {
    path: "/players",
    label: message("Players"),
    icon: GameController03Icon,
    need: "console",
  },
  {
    path: "/usage",
    label: message("Usage"),
    icon: ChartLineData01Icon,
    extra: true,
    need: "console",
  },
  {
    path: "/files",
    label: message("Files"),
    icon: Folder01Icon,
    need: "files",
  },
  {
    path: "/software",
    label: message("Software"),
    icon: PuzzleIcon,
    need: "software",
  },
  {
    path: "/backups",
    label: message("Backups"),
    icon: ArchiveIcon,
    need: "backups",
  },
  {
    path: "/schedules",
    label: message("Schedules"),
    icon: Clock01Icon,
    need: "schedules",
  },
  {
    path: "/databases",
    label: message("Databases"),
    icon: DatabaseIcon,
    extra: true,
    need: "databases",
  },
  {
    path: "/network",
    label: message("Network"),
    icon: Globe02Icon,
    need: "admin",
  },
  {
    path: "/users",
    label: message("Users"),
    icon: UserMultipleIcon,
    extra: true,
    need: "admin",
  },
  {
    path: "/activity",
    label: message("Activity"),
    icon: Activity01Icon,
    extra: true,
    need: "activity",
  },
  {
    path: "/settings",
    label: message("Settings"),
    icon: Settings02Icon,
    need: "admin",
  },
  {
    path: "/manage",
    label: message("Manage"),
    icon: Wrench01Icon,
    extra: true,
    need: "admin",
  },
]

const ADMIN_TABS: Tab[] = [
  { path: "", label: message("General"), icon: SecurityCheckIcon },
  { path: "/services", label: message("Services"), icon: Layers01Icon },
  { path: "/nodes", label: message("Nodes"), icon: CloudServerIcon },
  { path: "/storage", label: message("Storage"), icon: HardDriveIcon },
  { path: "/registries", label: message("Registries"), icon: ContainerIcon },
  { path: "/domains", label: message("Domains"), icon: Globe02Icon },
  { path: "/eggs", label: message("Eggs"), icon: GameController03Icon },
  { path: "/activity", label: message("Activity"), icon: Activity01Icon },
  { path: "/updates", label: message("Updates"), icon: SystemUpdate01Icon },
]

const SETTINGS_TABS: Tab[] = [
  { path: "", label: message("Profile"), icon: UserCircleIcon },
  { path: "/email", label: message("Email"), icon: Mail01Icon },
  { path: "/security", label: message("Security"), icon: LockPasswordIcon },
  {
    path: "/api-keys",
    label: message("API keys"),
    icon: Key01Icon,
    need: "admin",
  },
]

/** The parts of the open service that someone can use, right below the main navigation. */
export function ServiceTabs({
  service: { id, permissions, has_software, has_properties, has_players },
}: {
  service: ServiceDetails
}) {
  const { t } = useTranslate()

  const tabs = SERVICE_TABS.filter(({ path, need }) => {
    if (path === "/software" && !has_software) return false
    if (path === "/players" && !has_players) return false
    // Someone who can change files can also change the Minecraft settings there.
    if (path === "/settings" && has_properties && permissions.includes("files"))
      return true
    return !need || permissions.includes(need)
  })
  return <Tabs label={t("Service")} base={`/services/${id}`} tabs={tabs} />
}

export function AdminTabs() {
  const { t } = useTranslate()

  return <Tabs label={t("Admin")} base="/admin" tabs={ADMIN_TABS} />
}

/** The parts of your own account. */
export function SettingsTabs({ isAdmin }: { isAdmin: boolean }) {
  const { t } = useTranslate()

  const tabs = SETTINGS_TABS.filter(({ need }) => !need || isAdmin)
  return <Tabs label={t("Settings")} base="/settings" tabs={tabs} />
}

/** Takes up the same space until the tabs are there. */
export function TabsPlaceholder() {
  return <div className="h-13 border-b bg-white dark:bg-card" />
}

function Tabs({
  label,
  base,
  tabs,
}: {
  label: string
  base: string
  tabs: Tab[]
}) {
  const { t } = useTranslate()

  const pathname = useShownPath()
  const list = useRef<HTMLDivElement>(null)
  const isCurrent = ({ path }: Tab) =>
    pathname === base + path ||
    (path !== "" && pathname.startsWith(`${base}${path}/`))
  const isLong = tabs.length > MOST
  const more = isLong ? tabs.filter(({ extra }) => extra) : []
  const opened = more.find(isCurrent)

  // They don't all fit on a phone.
  useEffect(() => {
    list.current
      ?.querySelector("[aria-current]")
      ?.scrollIntoView({ block: "nearest", inline: "center" })
  }, [pathname])

  if (!tabs.length) return null
  return (
    <nav
      aria-label={label}
      className="border-b bg-white text-ink dark:bg-card dark:text-foreground"
    >
      <div className="mx-auto flex max-w-5xl px-2 sm:px-5">
        <div
          ref={list}
          className="flex min-w-0 overflow-x-auto [scrollbar-width:none]"
        >
          {tabs
            .filter((tab) => !more.includes(tab))
            .map((tab) => (
              <Link
                key={tab.path}
                href={base + tab.path}
                aria-current={isCurrent(tab) ? "page" : undefined}
                className={cn(TAB, isCurrent(tab) && CURRENT)}
              >
                <Icon icon={tab.icon} className="size-5" />
                {t(tab.label)}
              </Link>
            ))}
        </div>
        {more.length > 0 && (
          <DropdownMenu>
            <DropdownMenuTrigger
              aria-label={
                opened ? t("{tab}, more", { tab: t(opened.label) }) : t("More")
              }
              className={cn(
                TAB,
                "ml-auto data-popup-open:text-foreground",
                opened && CURRENT
              )}
            >
              {opened ? t(opened.label) : t("More")}
              <Icon icon={ArrowDown01Icon} className="size-4" />
            </DropdownMenuTrigger>
            <DropdownMenuContent align="end" className="w-48 p-1.5">
              {more.map((tab) => (
                <DropdownMenuItem
                  key={tab.path}
                  className={cn(
                    "cursor-pointer gap-2.5 px-3 py-2",
                    tab === opened && "font-semibold"
                  )}
                  render={
                    <Link
                      href={base + tab.path}
                      aria-current={tab === opened ? "page" : undefined}
                    />
                  }
                >
                  <Icon icon={tab.icon} className="size-5" />
                  {t(tab.label)}
                </DropdownMenuItem>
              ))}
            </DropdownMenuContent>
          </DropdownMenu>
        )}
      </div>
    </nav>
  )
}

const TAB =
  "flex h-13 shrink-0 cursor-pointer items-center gap-2 border-y-3 border-transparent px-2.5 text-sm font-medium text-muted-foreground outline-none hover:border-b-border focus-visible:ring-3 focus-visible:ring-ring focus-visible:ring-inset"
const CURRENT = "border-b-primary text-foreground hover:border-b-primary"
