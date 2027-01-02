"use client"

import { useTranslate } from "@tolgee/react"
import {
  ArrowDown01Icon,
  ContainerIcon,
  DatabaseIcon,
  GameController03Icon,
  GithubIcon,
  Layers01Icon,
  PackageIcon,
} from "@hugeicons/core-free-icons"
import type { IconSvgElement } from "@hugeicons/react"
import Link from "next/link"

import { Icon } from "@/components/icon"
import { Button, buttonVariants } from "@/components/ui/button"
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuGroup,
  DropdownMenuItem,
  DropdownMenuLabel,
  DropdownMenuSeparator,
  DropdownMenuSub,
  DropdownMenuSubContent,
  DropdownMenuSubTrigger,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu"
import type { Template } from "@/lib/api"
import { byGroup } from "@/lib/groups"
import { cn } from "@/lib/utils"

type Choice = Pick<Template, "id" | "name" | "description" | "kind" | "group">

/** The buttons that add a service. Databases and apps open a menu of templates. */
export function AddService({ templates }: { templates: Choice[] }) {
  const { t } = useTranslate()

  return (
    <div className="flex flex-wrap gap-2">
      <TemplateMenu
        label={t("Add database")}
        icon={DatabaseIcon}
        templates={templates.filter(({ kind }) => kind === "database")}
      />
      <TemplateMenu
        label={t("Add app")}
        icon={Layers01Icon}
        templates={templates.filter(({ kind }) => kind === "app")}
      />
      <TemplateMenu
        label={t("Add game server")}
        icon={GameController03Icon}
        templates={templates.filter(({ kind }) => kind === "game")}
      />
      <Link
        href="/admin/services/new/custom"
        className={cn(buttonVariants({ variant: "outline", size: "lg" }))}
      >
        <Icon icon={PackageIcon} />
        {t("Add Docker image")}
      </Link>
      <Link
        href="/admin/services/new/compose"
        className={cn(buttonVariants({ variant: "outline", size: "lg" }))}
      >
        <Icon icon={ContainerIcon} />
        {t("Add Docker Compose")}
      </Link>
      <Link
        href="/admin/services/new/github"
        className={cn(buttonVariants({ variant: "outline", size: "lg" }))}
      >
        <Icon icon={GithubIcon} />
        {t("Deploy from GitHub")}
      </Link>
    </div>
  )
}

function TemplateMenu({
  label,
  icon,
  templates,
}: {
  label: string
  icon: IconSvgElement
  templates: Choice[]
}) {
  const { t } = useTranslate()
  const isEgg = ({ group }: Choice) => group !== undefined
  const eggs = byGroup(templates.filter(isEgg))

  return (
    <DropdownMenu>
      <DropdownMenuTrigger render={<Button variant="outline" size="lg" />}>
        <Icon icon={icon} />
        {label}
        <Icon icon={ArrowDown01Icon} />
      </DropdownMenuTrigger>
      <DropdownMenuContent className="w-72 max-w-[calc(100vw-2rem)]">
        {eggs.length > 0 && (
          <>
            <DropdownMenuGroup>
              <DropdownMenuLabel className="px-3">
                {t("Eggs")}
              </DropdownMenuLabel>
              {eggs.map(([group, eggs]) => (
                <DropdownMenuSub key={group}>
                  <DropdownMenuSubTrigger className="cursor-pointer px-3 py-2 font-semibold">
                    {group ?? t("Other")}
                  </DropdownMenuSubTrigger>
                  <DropdownMenuSubContent className="w-72 max-w-[calc(100vw-2rem)]">
                    <Items templates={eggs} />
                  </DropdownMenuSubContent>
                </DropdownMenuSub>
              ))}
            </DropdownMenuGroup>
            <DropdownMenuSeparator />
            <DropdownMenuGroup>
              <DropdownMenuLabel className="px-3">
                {t("Built in")}
              </DropdownMenuLabel>
              <Items templates={templates.filter((one) => !isEgg(one))} />
            </DropdownMenuGroup>
          </>
        )}
        {eggs.length === 0 && <Items templates={templates} />}
      </DropdownMenuContent>
    </DropdownMenu>
  )
}

function Items({ templates }: { templates: Choice[] }) {
  return templates.map(({ id, name, description }) => (
    <DropdownMenuItem
      key={id}
      className="cursor-pointer px-3 py-2"
      render={<Link href={`/admin/services/new/${id}`} />}
    >
      <span className="min-w-0">
        <span className="block font-semibold">{name}</span>
        <span className="line-clamp-2 text-muted-foreground">
          {description}
        </span>
      </span>
    </DropdownMenuItem>
  ))
}
