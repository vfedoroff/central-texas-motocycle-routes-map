FROM golang:1.27.5-bookworm AS builder

WORKDIR /src

COPY go.mod go.sum ./
RUN go mod download

# Copy Go sources before content/config so content edits never invalidate go build.
COPY cmd/ride-atlas-api ./cmd/ride-atlas-api
COPY internal ./internal

RUN CGO_ENABLED=0 GOOS=linux go build -trimpath -ldflags="-s -w" -o /out/ride-atlas-api ./cmd/ride-atlas-api

FROM gcr.io/distroless/static-debian12:nonroot

WORKDIR /app

COPY --from=builder /out/ride-atlas-api /app/ride-atlas-api
COPY content/states /app/content/states
COPY content/posts /app/content/posts
COPY config/site.json /app/config/site.json

USER nonroot:nonroot

ENV PORT=8080 \
    CONTENT_ROOT=/app

EXPOSE 8080

CMD ["/app/ride-atlas-api"]
