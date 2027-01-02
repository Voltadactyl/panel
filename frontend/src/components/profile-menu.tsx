"use client"

import { useTranslate } from "@tolgee/react"
import {
  ArrowDown01Icon,
  Logout01Icon,
  SecurityCheckIcon,
  Settings01Icon,
} from "@hugeicons/core-free-icons"
import Link from "next/link"

import { Avatar } from "@/components/avatar"
import { Icon } from "@/components/icon"
import { leave } from "@/components/log-out-button"
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu"
import type { Person } from "@/lib/api"

export type Profile = Pick<
  Person,
  "id" | "picture" | "username" | "first_name" | "last_name" | "is_admin"
>

const ITEM = "cursor-pointer gap-2.5 px-3 py-2"

/** Everything about your own account, and the admin page. */
export function ProfileMenu({ user }: { user?: Profile }) {
  const { t } = useTranslate()

  return (
    <DropdownMenu>
      <DropdownMenuTrigger
        aria-label={t("Profile")}
        className="flex items-center gap-1.5 rounded-sm py-1.5 text-sm font-medium outline-none hover:text-white focus-visible:ring-3 focus-visible:ring-bone"
      >
        <Avatar id={user?.id} picture={user?.picture} />
        <span className="hidden sm:inline">{user?.first_name}</span>
        <Icon icon={ArrowDown01Icon} className="size-4" />
      </DropdownMenuTrigger>
      <DropdownMenuContent align="end" sideOffset={14} className="w-60 p-1.5">
        {user && (
          <div className="mb-1.5 border-b px-3 pt-1.5 pb-3">
            <p className="font-semibold break-words">
              {user.first_name} {user.last_name}
            </p>
            <p className="text-sm break-all text-muted-foreground">
              {user.username}
            </p>
          </div>
        )}
        {user?.is_admin && (
          <DropdownMenuItem className={ITEM} render={<Link href="/admin" />}>
            <Icon icon={SecurityCheckIcon} className="size-5" />
            {t("Admin")}
          </DropdownMenuItem>
        )}
        <DropdownMenuItem className={ITEM} render={<Link href="/settings" />}>
          <Icon icon={Settings01Icon} className="size-5" />
          {t("Settings")}
        </DropdownMenuItem>
        <DropdownMenuItem
          variant="destructive"
          onClick={leave}
          className={`${ITEM} mt-1.5 bg-[#b3261e] font-medium data-[variant=destructive]:text-white data-[variant=destructive]:focus:bg-[#8f1d17] data-[variant=destructive]:focus:text-white dark:data-[variant=destructive]:focus:bg-[#8f1d17] data-[variant=destructive]:*:[svg]:text-white`}
        >
          <Icon icon={Logout01Icon} className="size-5" />
          {t("Log out")}
        </DropdownMenuItem>
      </DropdownMenuContent>
    </DropdownMenu>
  )
}
