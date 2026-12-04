# ==============================================================================
# Stage 1 — Rust Builder (Cached workspace compilation)
# ==============================================================================
FROM rust:1.85-bookworm AS builder

WORKDIR /usr/src/andando

COPY Cargo.toml clippy.toml ./
COPY crates ./crates
COPY apps/andando-daemon ./apps/andando-daemon
COPY apps/andando-cli ./apps/andando-cli

RUN cargo build --release --bin andando-daemon --bin andando

# ==============================================================================
# Stage 2 — Minimal Hardened Runtime (~25 MB footprint, non-root user)
# ==============================================================================
FROM debian:bookworm-slim AS runtime

RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates curl \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --system --uid 10001 --create-home --home-dir /var/lib/andando andando

WORKDIR /opt/andando

COPY --from=builder /usr/src/andando/target/release/andando-daemon /usr/local/bin/andando-daemon
COPY --from=builder /usr/src/andando/target/release/andando /usr/local/bin/andando
COPY skills ./skills
COPY agents ./agents

RUN mkdir -p /var/lib/andando/data /var/lib/andando/generated-projects /var/lib/andando/generated-content \
    && chown -R andando:andando /opt/andando /var/lib/andando

USER andando

ENV ANDANDO_HOST=0.0.0.0 \
    ANDANDO_PORT=4747 \
    ANDANDO_MODE=remote_vps \
    ANDANDO_DATA_DIR=/var/lib/andando/data \
    ANDANDO_SKILLS_DIR=/opt/andando/skills \
    ANDANDO_AGENTS_DIR=/opt/andando/agents

EXPOSE 4747

HEALTHCHECK --interval=30s --timeout=5s --start-period=10s --retries=3 \
  CMD curl -fsS http://127.0.0.1:4747/api/v1/health || exit 1

ENTRYPOINT ["/usr/local/bin/andando-daemon"]
