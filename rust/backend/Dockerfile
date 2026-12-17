# 构建上下文：./rust/backend（见根 docker-compose.yml）
# 与 docker-compose.yml 的 postgres 镜像保持同一加速源；能直连 Docker Hub 时可去掉前缀
ARG RUST_IMAGE=docker.m.daocloud.io/library/rust:1.100-bookworm
ARG RUNTIME_IMAGE=docker.m.daocloud.io/library/debian:bookworm-slim
FROM ${RUST_IMAGE} AS builder
WORKDIR /build
COPY . .
RUN cargo build --release --manifest-path app/Cargo.toml

FROM ${RUNTIME_IMAGE}
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates curl \
    && rm -rf /var/lib/apt/lists/*
COPY --from=builder /build/app/target/release/aa-check-backend /usr/local/bin/aa-check-backend
RUN mkdir -p /data/uploads
ENV PORT=8080 \
    UPLOAD_DIR=/data/uploads \
    IMAGE_URL_PREFIX=/images
EXPOSE 8080
CMD ["aa-check-backend"]
