# syntax=docker/dockerfile:1
# Null CRM API server image.
# The web UI is built separately with `dx build --web` (Dioxus 0.7) and can be served by
# the same server by mounting it and setting UI_DIST_DIR.

FROM rust:1-bookworm AS builder
WORKDIR /app

COPY Cargo.toml Cargo.lock ./
COPY crates ./crates
RUN cargo build --release -p null-crm-server --bin null-crm-server

FROM debian:bookworm-slim AS runtime
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates \
    && rm -rf /var/lib/apt/lists/*

COPY --from=builder /app/target/release/null-crm-server /usr/local/bin/null-crm-server

ENV BIND_ADDR=0.0.0.0:8080
EXPOSE 8080
CMD ["null-crm-server"]
