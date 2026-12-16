# syntax=docker/dockerfile:1

FROM rust:1.99-slim-bookworm AS builder
WORKDIR /src

COPY Cargo.toml Cargo.lock ./
COPY crates ./crates
COPY services ./services
COPY content ./content
COPY config ./config

RUN cargo build --release --locked -p ride-atlas-api

FROM gcr.io/distroless/cc-debian12:nonroot
WORKDIR /app

COPY --from=builder /src/target/release/ride-atlas-api /app/ride-atlas-api
COPY --from=builder /src/content /app/content
COPY --from=builder /src/config/site.json /app/config/site.json

USER nonroot:nonroot
ENV PORT=8080
ENV CONTENT_ROOT=/app
ENV RUST_LOG=ride_atlas_api=info,tower_http=warn

EXPOSE 8080
CMD ["/app/ride-atlas-api"]
