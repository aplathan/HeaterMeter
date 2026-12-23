# syntax=docker/dockerfile:1
#
# The web site for a HeaterMeter. Build from heatermeter-neo/:
#   docker build -f crates/hm-site/Dockerfile -t hm-site .
# Toolchains exist only in the build stages; what runs is one binary with the
# web pages and SQLite inside.

FROM node:24-slim AS web
WORKDIR /web
COPY web/package.json web/package-lock.json ./
RUN npm ci --no-audit --no-fund
COPY web ./
RUN npx vite build --config vite.site.config.ts

FROM rust:1-slim-trixie AS build
RUN apt-get update && apt-get install -y --no-install-recommends gcc libc6-dev
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY crates ./crates
COPY --from=web /web/dist-site ./web/dist-site
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/src/target \
    cargo build --release --locked -p hm-site && cp target/release/hm-site /hm-site
RUN mkdir /data

FROM gcr.io/distroless/cc-debian13:nonroot
COPY --from=build /hm-site /hm-site
COPY --from=build --chown=65532:65532 /data /data
ENV HM_DB=/data/site.db HM_PUBLIC=0.0.0.0:8080 HM_ADMIN=0.0.0.0:8081
VOLUME /data
USER 65532:65532
ENTRYPOINT ["/hm-site"]
