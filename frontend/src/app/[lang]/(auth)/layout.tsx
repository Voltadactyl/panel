import { Suspense } from "react"

import { LanguagePicker } from "@/components/language-picker"
import { brandName, logoUrl } from "@/lib/brand"
import { getSession } from "@/lib/session"

export default function AuthLayout({
  children,
}: {
  children: React.ReactNode
}) {
  return (
    <div className="grid min-h-dvh grid-rows-[auto_1fr] md:grid-cols-2 md:grid-rows-1">
      <div className="flex min-h-21 items-center gap-2 bg-ink px-5 py-4 text-bone md:flex-col md:justify-center md:gap-4">
        <Suspense>
          <Brand />
        </Suspense>
      </div>
      <main className="flex justify-center px-5 py-12 md:items-center md:px-10">
        <div className="w-full max-w-sm">
          {children}
          <div className="mt-12">
            <LanguagePicker />
          </div>
        </div>
      </main>
    </div>
  )
}

async function Brand() {
  const session = await getSession()
  const brand = session.ok ? session.data.brand : undefined

  return (
    <>
      {/* eslint-disable-next-line @next/next/no-img-element -- one small image, nothing to optimise */}
      <img
        src={logoUrl(brand)}
        alt=""
        width={280}
        height={280}
        className="size-13 object-contain md:size-70"
      />
      <p className="wordmark text-center text-xl break-words md:max-w-full md:text-5xl">
        {brandName(brand)}
      </p>
    </>
  )
}
