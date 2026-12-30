"use client"

import {
  Activity01Icon,
  Clock01Icon,
  CloudServerIcon,
  ComputerTerminal01Icon,
  DatabaseIcon,
  Folder01Icon,
  Globe02Icon,
  SecurityCheckIcon,
  Settings02Icon,
  Wrench01Icon,
} from "@hugeicons/core-free-icons"
import Link from "next/link"
import { usePathname } from "next/navigation"
import { Suspense, useEffect, useRef } from "react"

import { Icon } from "@/components/icon"
import { cn } from "@/lib/utils"

const SERVICE_TABS = [
  { path: "", label: "Console", icon: ComputerTerminal01Icon },
  { path: "/files", label: "Files", icon: Folder01Icon },
  { path: "/network", label: "Network", icon: Globe02Icon },
  { path: "/databases", label: "Databases", icon: DatabaseIcon },
  { path: "/schedules", label: "Schedules", icon: Clock01Icon },
  { path: "/settings", label: "Settings", icon: Settings02Icon },
  { path: "/manage", label: "Manage", icon: Wrench01Icon },
]

const ADMIN_TABS = [
  { path: "", label: "General", icon: SecurityCheckIcon },
  { path: "/nodes", label: "Nodes", icon: CloudServerIcon },
  { path: "/activity", label: "Activity", icon: Activity01Icon },
]

/** The parts of the open service or of the admin panel, right below the main navigation. */
export function PageTabs() {
  return (
    // The path isn't known yet while pages with an id are prerendered.
    <Suspense>
      <Tabs />
    </Suspense>
  )
}

function Tabs() {
  const pathname = usePathname()
  const service = /^\/services\/\d+/.exec(pathname)?.[0]
  const base = service ?? /^\/admin(?=\/|$)/.exec(pathname)?.[0]
  const tabs = service ? SERVICE_TABS : ADMIN_TABS
  const list = useRef<HTMLDivElement>(null)

  // They don't all fit on a phone.
  useEffect(() => {
    list.current
      ?.querySelector("[aria-current]")
      ?.scrollIntoView({ block: "nearest", inline: "center" })
  }, [pathname])

  if (!base) return null
  return (
    <nav
      aria-label={service ? "Service" : "Admin"}
      className="border-b bg-white text-ink dark:bg-card dark:text-foreground"
    >
      <div
        ref={list}
        className="mx-auto flex max-w-5xl overflow-x-auto px-2 [scrollbar-width:none] sm:px-5"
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
                "flex h-13 shrink-0 items-center gap-2 border-y-3 border-transparent px-3 text-sm font-medium text-muted-foreground outline-none hover:text-foreground focus-visible:ring-3 focus-visible:ring-ring focus-visible:ring-inset",
                current && "border-b-primary text-foreground"
              )}
            >
              <Icon icon={icon} className="size-5" />
              {label}
            </Link>
          )
        })}
      </div>
    </nav>
  )
}
