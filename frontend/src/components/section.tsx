/** A titled part of a settings page, with its description beside the content. */
export function Section({
  id,
  title,
  description,
  children,
}: {
  /** What links to this part end with. */
  id?: string
  title: string
  description: string
  children: React.ReactNode
}) {
  return (
    <section
      id={id}
      className="grid scroll-mt-2 gap-x-12 gap-y-5 border-t py-10 md:grid-cols-[1fr_1.6fr]"
    >
      <div>
        <h2 className="text-xl font-bold">{title}</h2>
        <p className="mt-2 max-w-sm text-muted-foreground">{description}</p>
      </div>
      <div className="max-w-md">{children}</div>
    </section>
  )
}
