# syntax=docker/dockerfile:1
# The dopbase image. `bun run publish:docker` builds it for linux/amd64 and
# linux/arm64 with the repository root as the context. DOPBASE_SOURCE picks
# where the binary comes from:
#
#   release  the GitHub release archive, checked against checksums.txt
#   source   this checkout, compiled for the target platform
#
# Both run on the build machine's own platform, so nothing compiles under
# emulation. Only the small final stage runs once per target platform, and it
# keeps nothing from them except the static binary.

ARG DOPBASE_SOURCE=release
ARG ALPINE_VERSION=3.24
ARG RUST_VERSION=1.98.0
ARG BUN_VERSION=1.4.0
ARG XX_VERSION=1.6.1

FROM --platform=$BUILDPLATFORM tonistiigi/xx:${XX_VERSION} AS xx

# The release binary for the target platform.
FROM --platform=$BUILDPLATFORM alpine:${ALPINE_VERSION} AS binary-release
RUN apk add --no-cache curl
ARG DOPBASE_VERSION
ARG TARGETARCH
WORKDIR /release
RUN <<EOF
set -eu
test -n "$DOPBASE_VERSION"
base="https://github.com/dophq/dopbase/releases/download/${DOPBASE_VERSION}"
archive="dopbase_${DOPBASE_VERSION}_linux_${TARGETARCH}.tar.gz"
curl -fsSL --retry 3 --connect-timeout 10 -o checksums.txt "$base/checksums.txt"
curl -fsSL --retry 3 --connect-timeout 10 -o "$archive" "$base/$archive"
line=$(grep "  ${archive}\$" checksums.txt || true)
if [ -z "$line" ]; then
  echo "checksums.txt has no entry for $archive." >&2
  exit 1
fi
echo "$line" | sha256sum -c -
tar -xzf "$archive" dopbase
mv dopbase /dopbase
EOF

# The Admin UI is the same on every platform, so it builds once.
FROM --platform=$BUILDPLATFORM oven/bun:${BUN_VERSION}-alpine AS ui
WORKDIR /src
# A workspace install needs every member's package.json, but only the UI's
# dependencies are installed.
COPY package.json bun.lock ./
COPY ui/package.json ./ui/
COPY docs/package.json ./docs/
COPY e2e/package.json ./e2e/
RUN --mount=type=cache,target=/root/.bun/install/cache \
    bun install --frozen-lockfile --filter ./ui
COPY ui ./ui
RUN bun run build:ui

# This checkout, cross-compiled to a static musl binary with clang and lld.
# The target folder is a cache mount, so later builds only recompile what
# changed. Each platform has its own, because a build locks the one it uses
# and a shared one would make the platforms wait for each other.
FROM --platform=$BUILDPLATFORM rust:${RUST_VERSION}-alpine${ALPINE_VERSION} AS binary-source
COPY --from=xx / /
# utoipa-swagger-ui's build script downloads Swagger UI with curl.
RUN apk add --no-cache clang lld curl musl-dev
ARG TARGETPLATFORM
RUN xx-apk add --no-cache musl-dev gcc && xx-cargo --setup-target-triple
WORKDIR /src
COPY app ./app
COPY --from=ui /src/ui/dist ./ui/dist
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/src/app/target,id=dopbase-target-${TARGETPLATFORM},sharing=locked \
    xx-cargo build --manifest-path app/Cargo.toml --locked --release \
    && cp "app/target/$(xx-cargo --print-target-triple)/release/dopbase" /dopbase \
    && xx-verify --static /dopbase

FROM binary-${DOPBASE_SOURCE} AS binary

# Alpine's base already carries the CA bundle that rustls reads, so nothing is
# installed here.
FROM alpine:${ALPINE_VERSION}

ARG DOPBASE_VERSION

COPY --from=binary /dopbase /usr/local/bin/dopbase

RUN <<EOF
set -eu
reported=$(dopbase --version)
if [ "$reported" != "v$DOPBASE_VERSION" ]; then
  echo "Expected v$DOPBASE_VERSION, but the binary reported $reported." >&2
  exit 1
fi
adduser -D -u 10001 dopbase
install -d -o dopbase -g dopbase /data
EOF

LABEL org.opencontainers.image.title="Dopbase" \
      org.opencontainers.image.description="Self-hosted, open-source secrets manager for developers and AI coding agents." \
      org.opencontainers.image.url="https://dopbase.com" \
      org.opencontainers.image.documentation="https://docs.dopbase.com" \
      org.opencontainers.image.source="https://github.com/dopbase/dopbase" \
      org.opencontainers.image.vendor="Dopbase" \
      org.opencontainers.image.licenses="Apache-2.0" \
      org.opencontainers.image.version="${DOPBASE_VERSION}"

ENV DOPBASE_HOST=0.0.0.0
ENV DOPBASE_DATA_DIR=/data

# The dopbase user by number: Kubernetes refuses a named user when a pod sets
# runAsNonRoot, since it can't tell that the name isn't root.
USER 10001:10001
WORKDIR /data

EXPOSE 8840

ENTRYPOINT ["dopbase"]
CMD ["server", "start"]
