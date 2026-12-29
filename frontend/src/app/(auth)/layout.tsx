import { APP_ICON_URL } from "@/lib/brand"

export default function AuthLayout({
  children,
}: {
  children: React.ReactNode
}) {
  return (
    <div className="grid min-h-dvh grid-rows-[auto_1fr] md:grid-cols-2 md:grid-rows-1">
      <div className="flex items-center gap-2 bg-ink px-5 py-4 text-bone md:flex-col md:justify-center md:gap-4">
        {/* eslint-disable-next-line @next/next/no-img-element -- small remote icon, nothing to optimise */}
        <img
          src={APP_ICON_URL}
          alt=""
          width={280}
          height={280}
          className="size-13 md:size-70"
        />
        <p className="wordmark text-xl md:text-5xl">Voltadactyl</p>
      </div>
      <main className="flex justify-center px-5 py-12 md:items-center md:px-10">
        <div className="w-full max-w-sm">{children}</div>
      </main>
    </div>
  )
}
