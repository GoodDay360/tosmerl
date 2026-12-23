# syntax=docker/dockerfile:1
#
# TosMerl all-in-one image: the backend serves the built frontend on one origin.
# The compose stack adds PostgreSQL so users do not need to configure a separate
# frontend or backend deployment.
#
# Stages:
#   frontend-builder  builds frontend/dist with same-origin VITE_API_BASE_URL=/api
#   backend-builder   cross-compiles the static musl tosmerl-server binary
#   final             minimal Alpine runtime with backend + frontend + entrypoint
#
# Examples:
#   docker build -t tosmerl .
#   docker buildx build --platform linux/amd64,linux/arm/v7 -t tosmerl .

FROM --platform=$BUILDPLATFORM node:22-alpine AS frontend-builder
WORKDIR /src/frontend

COPY frontend/package*.json ./
RUN npm ci --no-audit --no-fund

COPY frontend/ ./
# Keep host-local build output/env files out; the container build sets its own API URL.
RUN rm -rf dist .env .env.local \
    .env.development .env.development.local \
    .env.production .env.production.local \
    .env.test .env.test.local

ARG VITE_API_BASE_URL=/api
ENV VITE_API_BASE_URL=${VITE_API_BASE_URL}

RUN npm run build && npm run verify:dist


FROM --platform=$BUILDPLATFORM tonistiigi/xx:1.6.1 AS xx

FROM --platform=$BUILDPLATFORM rust:1-alpine AS backend-builder
COPY --from=xx / /
RUN apk add --no-cache clang lld perl
ARG TARGETPLATFORM
RUN xx-apk add --no-cache gcc musl-dev
WORKDIR /src

COPY backend/ ./backend/
RUN rm -rf /src/backend/target /src/backend/.env

WORKDIR /src/backend
RUN rustup target add "$(xx-cargo --print-target-triple)"
RUN SQLX_OFFLINE=true xx-cargo build --release --locked --bin tosmerl-server \
    && mkdir -p /out \
    && cp "target/$(xx-cargo --print-target-triple)/release/tosmerl-server" /out/tosmerl-server \
    && xx-verify --static /out/tosmerl-server


FROM alpine:3.22 AS final
RUN apk add --no-cache ca-certificates \
    && addgroup -S tosmerl \
    && adduser -S -G tosmerl tosmerl

WORKDIR /app
COPY --from=backend-builder /out/tosmerl-server /app/tosmerl-server
COPY --from=frontend-builder /src/frontend/dist /app/web
COPY docker/entrypoint.sh /usr/local/bin/tosmerl-entrypoint
RUN chmod +x /usr/local/bin/tosmerl-entrypoint

# Sensible all-in-one defaults; override with environment variables or compose.
ENV APP_ENV=production \
    SERVER_MODE=full \
    SERVER_HOST=0.0.0.0 \
    SERVER_PORT=8080 \
    FRONTEND_DIST=/app/web \
    FRONTEND_URL=http://localhost:8080 \
    PUBLIC_API_ENABLED=true \
    DATABASE_HOST=db \
    DATABASE_PORT=5432 \
    DATABASE_NAME=tosmerl \
    DATABASE_USER=tosmerl \
    DATABASE_SSL_MODE=disable \
    DATABASE_MAX_CONNECTIONS=10 \
    SIMKL_CLIENT_ID=tosmerl-docker-demo \
    PROVIDER_DATA_URL=https://raw.githubusercontent.com/GoodDay360/tosmerl/main/providers.json \
    ADMIN_USER=admin

USER tosmerl
EXPOSE 8080
HEALTHCHECK --interval=30s --timeout=5s --start-period=15s --retries=3 \
    CMD wget -qO- "http://127.0.0.1:${SERVER_PORT:-8080}/health" >/dev/null || exit 1
ENTRYPOINT ["/usr/local/bin/tosmerl-entrypoint"]
