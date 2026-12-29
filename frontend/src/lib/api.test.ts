import { afterEach, expect, test, vi } from "vitest"

import { api } from "./api"

afterEach(() => vi.unstubAllGlobals())

function stubFetch(response: () => Promise<Response>) {
  vi.stubGlobal("fetch", vi.fn(response))
}

test("returns data", async () => {
  stubFetch(async () => Response.json([]))
  expect(await api("/apps")).toEqual({ ok: true, data: [] })
})

test("handles an empty response", async () => {
  stubFetch(async () => new Response(null, { status: 204 }))
  expect((await api("/apps/1", { method: "DELETE" })).ok).toBe(true)
})

test("passes on the backend's error message", async () => {
  stubFetch(async () => Response.json({ error: "Taken." }, { status: 409 }))
  expect(await api("/apps")).toEqual({
    ok: false,
    status: 409,
    code: undefined,
    error: "Taken.",
  })
})

test("explains when the backend is down", async () => {
  stubFetch(async () => {
    throw new TypeError("fetch failed")
  })
  expect(await api("/apps")).toMatchObject({
    ok: false,
    error: expect.stringContaining("Can't reach the backend"),
  })
})

test("sends the session token", async () => {
  stubFetch(async () => Response.json([]))
  await api("/apps", { token: "abc" })
  const headers = vi.mocked(fetch).mock.calls[0][1]?.headers as Headers
  expect(headers.get("Authorization")).toBe("Bearer abc")
})
