"use client"

import Link from "next/link"
import { usePathname } from "next/navigation"

import { logOut } from "@/app/actions"
import { APP_ICON_URL } from "@/lib/brand"
import { cn } from "@/lib/utils"

const LINKS = [
  { href: "/", label: "Apps" },
  { href: "/server", label: "Server" },
]

/** Loads the login page from scratch, so no earlier pages stay in memory. */
async function leave() {
  await logOut()
  // eslint-disable-next-line @next/next/no-location-assign-relative-destination -- a full load is the point
  window.location.assign("/login")
}

export function SiteHeader({ isAdmin }: { isAdmin: boolean }) {
  const pathname = usePathname()
  const links = isAdmin ? [...LINKS, { href: "/admin", label: "Admin" }] : LINKS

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
          {links.map(({ href, label }) => (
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
        <form action={leave}>
          <button className="rounded-sm border border-bone/40 px-3 py-1.5 text-sm font-medium outline-none hover:border-bone focus-visible:ring-3 focus-visible:ring-bone">
            Log out
          </button>
        </form>
      </div>
    </header>
  )
}
