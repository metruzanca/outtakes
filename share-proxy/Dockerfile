FROM rust:1.98-slim AS builder
WORKDIR /app
COPY Cargo.toml Cargo.lock ./
COPY src ./src
RUN cargo build --release --locked

FROM debian:bookworm-slim
RUN useradd --system --uid 10001 --no-create-home app
COPY --from=builder /app/target/release/outtakes-share-proxy /usr/local/bin/outtakes-share-proxy
USER app
ENV PORT=8080
EXPOSE 8080
CMD ["/usr/local/bin/outtakes-share-proxy"]
