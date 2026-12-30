"use client"

import {
  Activity01Icon,
  CloudServerIcon,
  DashboardSquare01Icon,
} from "@hugeicons/core-free-icons"
import Link from "next/link"
import { usePathname } from "next/navigation"
import { Suspense } from "react"

import { Icon } from "@/components/icon"
import { ProfileMenu, type Profile } from "@/components/profile-menu"
import { APP_ICON_URL } from "@/lib/brand"
import { cn } from "@/lib/utils"

const LINKS = [
  { href: "/", label: "Services", icon: DashboardSquare01Icon },
  { href: "/nodes", label: "Nodes", icon: CloudServerIcon },
  {
    href: "/activity",
    label: "Activity",
    icon: Activity01Icon,
    adminOnly: true,
  },
]

export function SiteHeader({ user }: { user?: Profile }) {
  const isAdmin = !!user?.is_admin

  return (
    <header className="bg-ink text-bone">
      <div className="mx-auto flex max-w-5xl flex-wrap items-center gap-x-6 px-5 sm:h-18 sm:flex-nowrap sm:px-8">
        <Link
          href="/"
          className="mr-auto flex items-center gap-2 rounded-sm py-2 sm:py-0 outline-none focus-visible:ring-3 focus-visible:ring-bone"
        >
          {/* eslint-disable-next-line @next/next/no-img-element -- small remote icon, nothing to optimise */}
          <img
            src={APP_ICON_URL}
            alt=""
            width={52}
            height={52}
            className="-ml-1.5"
          />
          <span className="wordmark text-lg sm:text-xl">Voltadactyl</span>
        </Link>
        <nav
          aria-label="Main"
          className="order-last -mx-3 flex h-12 basis-full items-stretch gap-1 sm:order-none sm:mx-0 sm:h-full sm:basis-auto"
        >
          {/* The path isn't known yet while pages with an id are prerendered. */}
          <Suspense fallback={<NavLinks isAdmin={isAdmin} />}>
            <CurrentNavLinks isAdmin={isAdmin} />
          </Suspense>
        </nav>
        <ProfileMenu user={user} />
      </div>
    </header>
  )
}

function CurrentNavLinks({ isAdmin }: { isAdmin: boolean }) {
  return <NavLinks isAdmin={isAdmin} pathname={usePathname()} />
}

function NavLinks({
  isAdmin,
  pathname,
}: {
  isAdmin: boolean
  pathname?: string
}) {
  return LINKS.filter((link) => isAdmin || !link.adminOnly).map(
    ({ href, label, icon }) => {
      const section = href === "/" ? "/services" : href
      const current = pathname === href || pathname?.startsWith(`${section}/`)
      return (
        <Link
          key={href}
          href={href}
          aria-current={current ? "page" : undefined}
          className={cn(
            "flex items-center gap-2 border-y-4 border-transparent px-3 text-sm font-medium text-bone/75 outline-none hover:text-bone focus-visible:ring-3 focus-visible:ring-bone focus-visible:ring-inset",
            current && "border-b-[#f0673b] text-bone"
          )}
        >
          <Icon icon={icon} className="size-5" />
          {label}
        </Link>
      )
    }
  )
}
