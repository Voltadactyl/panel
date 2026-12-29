"use client"

import Link from "next/link"
import { usePathname } from "next/navigation"

import { APP_ICON_URL } from "@/lib/brand"
import { cn } from "@/lib/utils"

const LINKS = [
  { href: "/", label: "Apps" },
  { href: "/server", label: "Server" },
]

export function SiteHeader() {
  const pathname = usePathname()

  return (
    <header className="bg-ink text-bone">
      <div className="mx-auto flex h-18 max-w-5xl items-stretch justify-between gap-4 px-5 sm:px-8">
        <Link
          href="/"
          className="flex items-center gap-2 rounded-sm outline-none focus-visible:ring-3 focus-visible:ring-bone"
        >
          {/* eslint-disable-next-line @next/next/no-img-element -- small remote icon, nothing to optimise */}
          <img src={APP_ICON_URL} alt="" width={52} height={52} className="-ml-1.5" />
          <span className="wordmark text-lg sm:text-xl">Voltadactyl</span>
        </Link>
        <nav aria-label="Main" className="flex items-stretch gap-1">
          {LINKS.map(({ href, label }) => (
            <Link
              key={href}
              href={href}
              aria-current={pathname === href ? "page" : undefined}
              className={cn(
                "flex items-center border-y-4 border-transparent px-3 text-sm font-medium text-bone/75 outline-none hover:text-bone focus-visible:ring-3 focus-visible:ring-bone focus-visible:ring-inset",
                pathname === href && "border-b-[#f0673b] text-bone"
              )}
            >
              {label}
            </Link>
          ))}
        </nav>
      </div>
    </header>
  )
}
