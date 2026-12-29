FROM rust:1-slim-trixie AS backend
WORKDIR /src
COPY backend/ ./
RUN cargo build --locked --release

FROM node:22-trixie-slim AS frontend
WORKDIR /src
RUN corepack enable
COPY frontend/package.json frontend/pnpm-lock.yaml frontend/pnpm-workspace.yaml ./
RUN pnpm install --frozen-lockfile
COPY frontend/ ./
RUN NEXT_OUTPUT=standalone pnpm build

FROM node:22-trixie-slim
WORKDIR /app
ENV NODE_ENV=production VOLTADACTYL_DB=/data/voltadactyl.db
COPY --from=backend /src/target/release/voltadactyl /usr/local/bin/
COPY --from=frontend /src/.next/standalone ./
COPY --from=frontend /src/.next/static ./.next/static
COPY docker/start.sh /usr/local/bin/start.sh
RUN mkdir /data && chown node:node /data /app/.next
USER node
VOLUME /data
EXPOSE 3000
HEALTHCHECK --interval=30s --timeout=5s --start-period=10s CMD ["node", "-e", "Promise.all(['http://127.0.0.1:3000/', 'http://127.0.0.1:4000/api/health'].map((url) => fetch(url))).then((all) => process.exit(all.every((r) => r.ok) ? 0 : 1), () => process.exit(1))"]
CMD ["bash", "/usr/local/bin/start.sh"]
