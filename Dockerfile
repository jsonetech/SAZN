# SPDX-License-Identifier: Apache-2.0
FROM rust:1.100-bookworm AS builder

RUN apt-get update \
    && apt-get install -y --no-install-recommends \
        build-essential \
        ca-certificates \
        git \
        pkg-config \
    && rm -rf /var/lib/apt/lists/*

WORKDIR /app
COPY Cargo.toml Cargo.lock ./
COPY crates ./crates
COPY xtask ./xtask

RUN cargo build --locked --release -p sazn-server --bin sazn-server

FROM debian:bookworm-slim AS runtime

RUN apt-get update \
    && apt-get install -y --no-install-recommends \
        ca-certificates \
        curl \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --system --create-home --home-dir /var/lib/sazn --shell /usr/sbin/nologin sazn

WORKDIR /var/lib/sazn
COPY --from=builder /app/target/release/sazn-server /usr/local/bin/sazn-server

USER sazn

ENV SAZN_BIND_ADDR=0.0.0.0:3000

EXPOSE 3000

HEALTHCHECK --interval=15s --timeout=5s --start-period=20s --retries=3 \
    CMD curl -sf http://127.0.0.1:3000/health || exit 1

ENTRYPOINT ["/usr/local/bin/sazn-server"]
