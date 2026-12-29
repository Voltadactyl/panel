/** A titled part of a settings page, with its description beside the content. */
export function Section({
  title,
  description,
  children,
}: {
  title: string
  description: string
  children: React.ReactNode
}) {
  return (
    <section className="grid gap-x-12 gap-y-5 border-t py-10 md:grid-cols-[1fr_1.6fr]">
      <div>
        <h2 className="text-xl font-bold">{title}</h2>
        <p className="mt-2 max-w-sm text-muted-foreground">{description}</p>
      </div>
      <div className="max-w-md">{children}</div>
    </section>
  )
}
