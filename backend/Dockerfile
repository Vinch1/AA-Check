# 构建上下文：./backend（见根 docker-compose.yml）
# 与 docker-compose.yml 的 postgres 镜像保持同一加速源；能直连 Docker Hub 时可去掉前缀
ARG GRADLE_IMAGE=docker.m.daocloud.io/library/gradle:8.10.2-jdk21
ARG RUNTIME_IMAGE=docker.m.daocloud.io/library/eclipse-temurin:21-jre
FROM ${GRADLE_IMAGE} AS builder
WORKDIR /build
COPY . .
RUN gradle --no-daemon bootJar

FROM ${RUNTIME_IMAGE}
RUN apt-get update \
    && apt-get install -y --no-install-recommends curl \
    && rm -rf /var/lib/apt/lists/*
COPY --from=builder /build/build/libs/aa-check-backend-0.1.0.jar /app/app.jar
RUN mkdir -p /data/uploads
ENV UPLOAD_DIR=/data/uploads \
    IMAGE_URL_PREFIX=/images
EXPOSE 8080
ENTRYPOINT ["java", "-jar", "/app/app.jar"]
