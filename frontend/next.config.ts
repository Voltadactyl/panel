import type { NextConfig } from "next";

const nextConfig: NextConfig = {
  // The app follows standard Next.js conventions, so skip the generated AGENTS.md.
  agentRules: false,
  // The Docker build sets this to get a small self-contained server.
  output: process.env.NEXT_OUTPUT === "standalone" ? "standalone" : undefined,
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
