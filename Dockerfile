# Stage 0: The Builder
FROM rust:1.94.1-trixie AS builder
WORKDIR /app

RUN apt-get update && apt-get install -y pkg-config libssl-dev && rm -rf /var/lib/apt/lists/*

COPY . .
RUN cargo build --release

# Stage 1: The common runtime
FROM debian:trixie-slim AS runtime-base
RUN apt-get update && apt-get install -y \
    ca-certificates \
    libssl3 \
    && rm -rf /var/lib/apt/lists/*

# Stage 2: The Scheduler Runtime
FROM runtime-base AS scheduler
WORKDIR /usr/local/bin
COPY --from=builder /app/target/release/scheduler .
CMD ["./scheduler"]

# Stage 3: The Runner Runtime
FROM runtime-base AS runner
WORKDIR /usr/local/bin
COPY --from=builder /app/target/release/runner .
CMD ["./runner"]
