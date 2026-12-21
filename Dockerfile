FROM rust:1.91-bookworm AS builder
WORKDIR /app
COPY Cargo.toml Cargo.lock ./
COPY backend/Cargo.toml backend/Cargo.toml
COPY backend/migrations backend/migrations
COPY backend/src backend/src
COPY backend/resources/mock backend/resources/mock
RUN cargo build --locked --release -p letsorder-backend

FROM debian:bookworm-slim
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --system --uid 10001 --create-home app
WORKDIR /app
COPY --from=builder /app/target/release/letsorder-backend /usr/local/bin/letsorder-backend
COPY --from=builder /app/backend/resources/mock /app/resources/mock
ENV PORT=8080 LETSORDER_ENV=production LETSORDER_RESOURCE_DIR=/app/resources
EXPOSE 8080
USER app
CMD ["/usr/local/bin/letsorder-backend"]
