FROM rust:1-slim AS builder
WORKDIR /app
COPY Cargo.toml Cargo.lock* ./
COPY src ./src
RUN cargo build --release

FROM debian:stable-slim
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates && rm -rf /var/lib/apt/lists/*
COPY --from=builder /app/target/release/marketbridge-mcp /usr/local/bin/marketbridge-mcp
ENV MCP_BIND=0.0.0.0:8787
EXPOSE 8787
ENTRYPOINT ["marketbridge-mcp", "--transport", "http"]
