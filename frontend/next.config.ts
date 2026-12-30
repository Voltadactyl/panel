import type { NextConfig } from "next";

const nextConfig: NextConfig = {
  // The app follows standard Next.js conventions, so skip the generated AGENTS.md.
  agentRules: false,
  // The Docker build sets this to get a small self-contained server.
  output: process.env.NEXT_OUTPUT === "standalone" ? "standalone" : undefined,
  // Lets the browser's terminal reach the backend. The backend checks who is allowed in.
  rewrites: async () => [
    {
      source: "/terminal",
      destination: `${process.env.VOLTADACTYL_API_URL ?? "http://127.0.0.1:4000"}/api/terminal`,
    },
    // Checks for an API key itself, and tells assistants if theirs doesn't work.
    {
      source: "/api/mcp",
      destination: `${process.env.VOLTADACTYL_API_URL ?? "http://127.0.0.1:4000"}/api/mcp`,
    },
    // Lets Wings on the nodes ask the panel things. The backend checks the token of the node.
    {
      source: "/api/remote/:path*",
      destination: `${process.env.VOLTADACTYL_API_URL ?? "http://127.0.0.1:4000"}/api/remote/:path*`,
    },
    // Lets other programs use the backend, but only with an API key.
    {
      source: "/api/:path*",
      has: [
        { type: "header", key: "authorization", value: "Bearer volta_.*" },
      ],
      destination: `${process.env.VOLTADACTYL_API_URL ?? "http://127.0.0.1:4000"}/api/:path*`,
    },
  ],
  cacheComponents: true,
  partialPrefetching: true,
  turbopack: {
    rules: {
      "*.css": {
        loaders: ["@tailwindcss/turbopack"],
        as: "*.css",
      },
    },
  },
};

export default nextConfig;
