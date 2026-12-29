"use client"

import { ChevronDown } from "lucide-react"
import Link from "next/link"

import { Button, buttonVariants } from "@/components/ui/button"
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu"
import type { Template } from "@/lib/api"
import { cn } from "@/lib/utils"

/** The buttons that add a service. Databases and apps open a menu of templates. */
export function AddService({ templates }: { templates: Template[] }) {
  return (
    <div className="flex flex-wrap gap-2">
      <TemplateMenu
        label="Add database"
        templates={templates.filter(({ kind }) => kind === "database")}
      />
      <TemplateMenu
        label="Add app"
        templates={templates.filter(({ kind }) => kind === "app")}
      />
      <TemplateMenu
        label="Add game server"
        templates={templates.filter(({ kind }) => kind === "game")}
      />
      <Link
        href="/services/new/custom"
        className={cn(buttonVariants({ variant: "outline", size: "lg" }))}
      >
        Add Docker image
      </Link>
      <Link
        href="/services/new/github"
        className={cn(buttonVariants({ variant: "outline", size: "lg" }))}
      >
        Deploy from GitHub
      </Link>
    </div>
  )
}

function TemplateMenu({
  label,
  templates,
}: {
  label: string
  templates: Template[]
}) {
  return (
    <DropdownMenu>
      <DropdownMenuTrigger render={<Button variant="outline" size="lg" />}>
        {label}
        <ChevronDown aria-hidden />
      </DropdownMenuTrigger>
      <DropdownMenuContent className="w-72 max-w-[calc(100vw-2rem)]">
        {templates.map(({ id, name, description }) => (
          <DropdownMenuItem
            key={id}
            className="cursor-pointer px-3 py-2"
            render={<Link href={`/services/new/${id}`} />}
          >
            <span>
              <span className="block font-semibold">{name}</span>
              <span className="block text-muted-foreground">{description}</span>
            </span>
          </DropdownMenuItem>
        ))}
      </DropdownMenuContent>
    </DropdownMenu>
  )
}
