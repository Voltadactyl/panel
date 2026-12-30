"use client"

import { DashboardSquare01Icon } from "@hugeicons/core-free-icons"
import Link from "next/link"
import { usePathname } from "next/navigation"
import { Suspense } from "react"

import { Icon } from "@/components/icon"
import { ProfileMenu, type Profile } from "@/components/profile-menu"
import { APP_ICON_URL } from "@/lib/brand"
import { cn } from "@/lib/utils"

export function SiteHeader({ user }: { user?: Profile }) {
  return (
    <header className="bg-ink text-bone">
      <div className="mx-auto flex h-16 max-w-5xl items-center gap-x-2 px-5 sm:h-18 sm:gap-x-6 sm:px-8">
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
        <nav aria-label="Main" className="flex h-full items-stretch">
          {/* The path isn't known yet while pages with an id are prerendered. */}
          <Suspense fallback={<ServicesLink />}>
            <CurrentServicesLink />
          </Suspense>
        </nav>
        <ProfileMenu user={user} />
      </div>
    </header>
  )
}

function CurrentServicesLink() {
  const pathname = usePathname()
  return (
    <ServicesLink
      current={pathname === "/" || pathname.startsWith("/services/")}
    />
  )
}

function ServicesLink({ current = false }: { current?: boolean }) {
  return (
    <Link
      href="/"
      aria-current={current ? "page" : undefined}
      className={cn(
        "flex items-center gap-2 border-y-4 border-transparent px-3 text-sm font-medium text-bone/75 outline-none hover:text-bone focus-visible:ring-3 focus-visible:ring-bone focus-visible:ring-inset",
        current && "border-b-[#f0673b] text-bone"
      )}
    >
      <Icon icon={DashboardSquare01Icon} className="hidden size-5 sm:block" />
      Services
    </Link>
  )
}
