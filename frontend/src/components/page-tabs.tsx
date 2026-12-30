"use client"

import {
  Activity01Icon,
  ArchiveIcon,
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
  PuzzleIcon,
  Key01Icon,
  LockPasswordIcon,
  Mail01Icon,
  SecurityCheckIcon,
  Settings02Icon,
  UserCircleIcon,
  UserMultipleIcon,
  Wrench01Icon,
} from "@hugeicons/core-free-icons"
import type { IconSvgElement } from "@hugeicons/react"
import Link from "next/link"
import { usePathname } from "next/navigation"
import { useEffect, useRef } from "react"

import { Icon } from "@/components/icon"
import type { Permission, ServiceDetails } from "@/lib/api"
import { cn } from "@/lib/utils"

type Tab = {
  path: string
  label: string
  icon: IconSvgElement
  /** What someone needs to be allowed to do. */
  need?: Permission | "admin"
}

const SERVICE_TABS: Tab[] = [
  {
    path: "",
    label: "Console",
    icon: ComputerTerminal01Icon,
    need: "console",
  },
  {
    path: "/players",
    label: "Players",
    icon: GameController03Icon,
    need: "console",
  },
  {
    path: "/usage",
    label: "Usage",
    icon: ChartLineData01Icon,
    need: "console",
  },
  { path: "/files", label: "Files", icon: Folder01Icon, need: "files" },
  { path: "/software", label: "Software", icon: PuzzleIcon, need: "software" },
  { path: "/backups", label: "Backups", icon: ArchiveIcon, need: "backups" },
  {
    path: "/schedules",
    label: "Schedules",
    icon: Clock01Icon,
    need: "schedules",
  },
  {
    path: "/databases",
    label: "Databases",
    icon: DatabaseIcon,
    need: "databases",
  },
  { path: "/network", label: "Network", icon: Globe02Icon, need: "admin" },
  { path: "/users", label: "Users", icon: UserMultipleIcon, need: "admin" },
  {
    path: "/activity",
    label: "Activity",
    icon: Activity01Icon,
    need: "activity",
  },
  { path: "/settings", label: "Settings", icon: Settings02Icon, need: "admin" },
  { path: "/manage", label: "Manage", icon: Wrench01Icon, need: "admin" },
]

const ADMIN_TABS: Tab[] = [
  { path: "", label: "General", icon: SecurityCheckIcon },
  { path: "/nodes", label: "Nodes", icon: CloudServerIcon },
  { path: "/storage", label: "Storage", icon: HardDriveIcon },
  { path: "/registries", label: "Registries", icon: ContainerIcon },
  { path: "/domains", label: "Domains", icon: Globe02Icon },
  { path: "/eggs", label: "Eggs", icon: GameController03Icon },
  { path: "/activity", label: "Activity", icon: Activity01Icon },
]

const SETTINGS_TABS: Tab[] = [
  { path: "", label: "Profile", icon: UserCircleIcon },
  { path: "/email", label: "Email", icon: Mail01Icon },
  { path: "/security", label: "Security", icon: LockPasswordIcon },
  { path: "/api-keys", label: "API keys", icon: Key01Icon, need: "admin" },
]

/** The parts of the open service that someone can use, right below the main navigation. */
export function ServiceTabs({
  service: { id, permissions, has_software, has_properties, has_players },
}: {
  service: ServiceDetails
}) {
  const tabs = SERVICE_TABS.filter(({ path, need }) => {
    if (path === "/software" && !has_software) return false
    if (path === "/players" && !has_players) return false
    // Someone who can change files can also change the Minecraft settings there.
    if (path === "/settings" && has_properties && permissions.includes("files"))
      return true
    return !need || permissions.includes(need)
  })
  return <Tabs label="Service" base={`/services/${id}`} tabs={tabs} />
}

export function AdminTabs() {
  return <Tabs label="Admin" base="/admin" tabs={ADMIN_TABS} />
}

/** The parts of your own account. */
export function SettingsTabs({ isAdmin }: { isAdmin: boolean }) {
  const tabs = SETTINGS_TABS.filter(({ need }) => !need || isAdmin)
  return <Tabs label="Settings" base="/settings" tabs={tabs} />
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
  const pathname = usePathname()
  // All of a game server's tabs only fit on a normal screen if they're smaller.
  const isDense = tabs.length > 8
  const isFull = tabs.length > 12
  const list = useRef<HTMLDivElement>(null)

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
      <div
        ref={list}
        className={cn(
          "mx-auto flex max-w-5xl overflow-x-auto [scrollbar-width:none]",
          isFull ? "px-3" : isDense ? "px-3 sm:px-6" : "px-2 sm:px-5"
        )}
      >
        {tabs.map(({ path, label, icon }) => {
          const href = base + path
          const current =
            pathname === href || (path && pathname.startsWith(`${href}/`))
          return (
            <Link
              key={path}
              href={href}
              aria-current={current ? "page" : undefined}
              className={cn(
                "flex h-13 shrink-0 items-center border-y-3 border-transparent font-medium text-muted-foreground outline-none hover:text-foreground focus-visible:ring-3 focus-visible:ring-ring focus-visible:ring-inset",
                isDense ? "gap-1 px-1.5 text-[13px]" : "gap-2 px-3 text-sm",
                isFull && "sm:px-1",
                current && "border-b-primary text-foreground"
              )}
            >
              <Icon icon={icon} className={isDense ? "size-4" : "size-5"} />
              {label}
            </Link>
          )
        })}
      </div>
    </nav>
  )
}
