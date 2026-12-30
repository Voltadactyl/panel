import type { Metadata } from "next"
import { Suspense } from "react"

import { addBucket, removeBucket } from "@/app/actions"
import { ActionForm, Field } from "@/components/action-form"
import { LoadError } from "@/components/load-error"
import { RemoveButton } from "@/components/remove-button"
import type { Bucket } from "@/lib/api"
import { authedApi } from "@/lib/session"

export const metadata: Metadata = { title: "Storage" }

export default function StoragePage() {
  return (
    <>
      <h1 className="wordmark mb-3 text-4xl">Storage</h1>
      <p className="mb-8 max-w-xl text-muted-foreground">
        S3 buckets keep backups safe if a server breaks. Amazon S3, Cloudflare
        R2, Backblaze B2, Hetzner and others have them. Add one here, then
        choose it on the page of each node that should use it.
      </p>
      <Suspense
        fallback={<p className="text-muted-foreground">Loading buckets…</p>}
      >
        <Buckets />
      </Suspense>
    </>
  )
}

async function Buckets() {
  const buckets = await authedApi<Bucket[]>("/buckets")
  if (!buckets.ok) return <LoadError message={buckets.error} />

  return (
    <>
      {buckets.data.length > 0 && (
        <ul className="mb-12 border-t">
          {buckets.data.map(({ id, bucket, endpoint, backups }) => (
            <li
              key={id}
              className="flex items-center justify-between gap-4 border-b py-3"
            >
              <div className="min-w-0">
                <p className="font-semibold break-all">{bucket}</p>
                <p className="text-sm break-all text-muted-foreground">
                  {endpoint}, {backups} {backups === 1 ? "backup" : "backups"}
                </p>
              </div>
              <RemoveButton
                name={bucket}
                action={removeBucket.bind(null, id)}
                label="Remove bucket"
                description="The panel forgets this bucket and its keys. What's in it stays."
              />
            </li>
          ))}
        </ul>
      )}
      <h2 className="mb-5 text-xl font-bold">Add a bucket</h2>
      <ActionForm
        action={addBucket}
        submitLabel="Test and add"
        savedMessage="It works, and was added"
        className="max-w-md"
      >
        <Field
          label="Endpoint"
          name="endpoint"
          required
          maxLength={300}
          autoComplete="off"
          autoCapitalize="none"
          spellCheck={false}
          placeholder="https://s3.eu-central-1.amazonaws.com"
          hint="Without the name of the bucket"
        />
        <div className="grid gap-5 sm:grid-cols-2">
          <Field
            label="Bucket"
            name="bucket"
            required
            maxLength={63}
            autoComplete="off"
            autoCapitalize="none"
            spellCheck={false}
            hint="It has to exist already."
          />
          <Field
            label="Region"
            name="region"
            maxLength={60}
            autoComplete="off"
            autoCapitalize="none"
            spellCheck={false}
            placeholder="us-east-1"
            hint="Cloudflare R2 uses auto."
          />
        </div>
        <Field
          label="Access key"
          name="access_key"
          required
          maxLength={200}
          autoComplete="off"
          spellCheck={false}
        />
        <Field
          label="Secret key"
          name="secret_password"
          type="password"
          required
          maxLength={500}
          autoComplete="off"
          hint="Use keys that only work for this bucket. The panel's database stores them unencrypted."
        />
      </ActionForm>
    </>
  )
}
