/** Instead of a part of a service that someone can't use. */
export function NoAccess() {
  return (
    <p className="text-muted-foreground">
      You don&apos;t have access to this part. Ask an admin of this panel if you
      need it.
    </p>
  )
}
