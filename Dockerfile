# syntax=docker/dockerfile:1

ARG GIT_SHA=dev
ARG VITE_GOOGLE_CLIENT_ID=

# --- Frontend build ---
FROM node:22-alpine AS frontend
ARG VITE_GOOGLE_CLIENT_ID
WORKDIR /app/frontend

COPY frontend/package.json frontend/package-lock.json ./
RUN npm ci

COPY frontend/ ./
ENV VITE_GOOGLE_CLIENT_ID=${VITE_GOOGLE_CLIENT_ID}
RUN npm run build

# --- Rust build ---
FROM rust:1-bookworm AS backend
WORKDIR /app

# Build dependencies once, separately from the app source, for better layer caching.
COPY Cargo.toml Cargo.lock ./
RUN mkdir -p src && echo 'fn main() {}' > src/main.rs && cargo build --release --locked

COPY src ./src
RUN touch src/main.rs && cargo build --release --locked

# --- Runtime ---
FROM debian:bookworm-slim AS runtime

ARG GIT_SHA
RUN useradd --system --create-home --uid 10001 app

WORKDIR /app
COPY --from=backend /app/target/release/rust-orderbook /usr/local/bin/rust-orderbook
COPY --from=frontend /app/frontend/dist /app/frontend/dist

ENV BIND_ADDR=0.0.0.0:3000 \
    FRONTEND_DIST=/app/frontend/dist \
    GIT_SHA=${GIT_SHA}

EXPOSE 3000
USER app

CMD ["rust-orderbook"]
