"use client"

import { useShownPath } from "@/lib/use-language"
import { useTranslate } from "@tolgee/react"
import { DashboardSquare01Icon } from "@hugeicons/core-free-icons"
import Link from "next/link"

import { Suspense } from "react"

import { Icon } from "@/components/icon"
import { ProfileMenu, type Profile } from "@/components/profile-menu"
import type { Brand } from "@/lib/api"
import { brandName, logoUrl } from "@/lib/brand"
import { cn } from "@/lib/utils"

export function SiteHeader({
  user,
  brand,
}: {
  user?: Profile
  /** Nothing while the panel doesn't know it yet. */
  brand?: Brand
}) {
  const { t } = useTranslate()

  return (
    <header className="bg-ink text-bone">
      <div className="mx-auto flex h-16 max-w-5xl items-center gap-x-2 px-5 sm:h-18 sm:gap-x-6 sm:px-8">
        <Link
          href="/"
          className="mr-auto flex items-center gap-2 rounded-sm py-2 sm:py-0 outline-none focus-visible:ring-3 focus-visible:ring-bone"
        >
          {brand && (
            <>
              {/* eslint-disable-next-line @next/next/no-img-element -- small icon, nothing to optimise */}
              <img
                src={logoUrl(brand)}
                alt=""
                width={52}
                height={52}
                className={cn(
                  "size-13 shrink-0 object-contain",
                  brand.logo ? "p-1.5" : "-ml-1.5"
                )}
              />
              <span className="wordmark text-lg break-words sm:text-xl">
                {brandName(brand)}
              </span>
            </>
          )}
        </Link>
        <nav aria-label={t("Main")} className="flex h-full items-stretch">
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
  const pathname = useShownPath()
  return (
    <ServicesLink
      current={pathname === "/" || pathname.startsWith("/services/")}
      // The tabs below have a line of their own.
      hasLine={pathname === "/"}
    />
  )
}

function ServicesLink({
  current = false,
  hasLine = false,
}: {
  current?: boolean
  hasLine?: boolean
}) {
  const { t } = useTranslate()

  return (
    <Link
      href="/"
      aria-current={current ? "page" : undefined}
      className={cn(
        "flex items-center gap-2 border-y-4 border-transparent px-3 text-sm font-medium text-bone/75 outline-none hover:text-bone focus-visible:ring-3 focus-visible:ring-bone focus-visible:ring-inset",
        current && "text-bone",
        hasLine && "border-b-[#f0673b]"
      )}
    >
      <Icon icon={DashboardSquare01Icon} className="hidden size-5 sm:block" />
      {t("Services")}
    </Link>
  )
}
