# Stage 1: The Builder
FROM rust:1.94.1-trixie AS builder
WORKDIR /app

RUN apt-get update && apt-get install -y pkg-config libssl-dev && rm -rf /var/lib/apt/lists/*

COPY . .
RUN cargo build --release

# Stage 2: The Scheduler Runtime
FROM debian:trixie-slim AS scheduler
WORKDIR /usr/local/bin
COPY --from=builder /app/target/release/scheduler .
CMD ["./scheduler"]

# Stage 3: The Runner Runtime
FROM debian:trixie-slim AS runner
WORKDIR /usr/local/bin
COPY --from=builder /app/target/release/runner .
CMD ["./runner"]
