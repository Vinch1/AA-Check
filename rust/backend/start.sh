#!/bin/sh
set -eu

HERE=$(cd "$(dirname "$0")" && pwd)
MANIFEST="$HERE/app/Cargo.toml"
COMPOSE="$HERE/docker-compose.test.yml"
DB_CONTAINER=aacheck-rusttest-db

profile=dev
target=debug
build=1
manage_db=1
reset_db=0
port=${PORT:-8080}
db_url=${DATABASE_URL:-postgres://aacheck_rusttest:aacheck123@localhost:55432/aacheck_rusttest}
upload_dir=${UPLOAD_DIR:-$HERE/test-uploads}

die() { echo "错误: $*" >&2; exit 1; }

usage() {
    cat <<'HELP'
用法: rust/backend/start.sh [选项]

启动纯 Rust 后端（rust/backend/app）。默认使用独立的测试数据库，不会碰 backend/ 的 aacheck 库。

选项:
  --release          使用 release 构建（默认 debug）
  --debug            使用 debug 构建（默认）
  --port N           监听端口，默认 8080（或环境变量 PORT）
  --db-url URL       数据库连接串，默认测试库 aacheck_rusttest:55432（或环境变量 DATABASE_URL）
  --upload-dir DIR   图片上传目录，默认 rust/backend/test-uploads（或环境变量 UPLOAD_DIR）
  --reset-db         启动前重置测试库（只影响 aacheck_rusttest）
  --no-db            不启动/等待 Docker 测试库，适合已有外部数据库
  --no-build         不再执行 cargo build，直接运行已有二进制
  -h, --help         显示帮助

常用环境变量:
  PORT, DATABASE_URL, JWT_SECRET, UPLOAD_DIR, IMAGE_URL_PREFIX

示例:
  rust/backend/start.sh
  rust/backend/start.sh --release --port 8081
  rust/backend/start.sh --no-db --db-url postgres://aacheck:aacheck123@localhost:5432/aacheck
HELP
}

while [ "$#" -gt 0 ]; do
    case "$1" in
        --release) profile=release; target=release; shift ;;
        --debug) profile=dev; target=debug; shift ;;
        --port) [ "$#" -ge 2 ] || die "--port 缺少端口"; port=$2; shift 2 ;;
        --port=*) port=${1#*=}; shift ;;
        --db-url) [ "$#" -ge 2 ] || die "--db-url 缺少连接串"; db_url=$2; shift 2 ;;
        --db-url=*) db_url=${1#*=}; shift ;;
        --upload-dir) [ "$#" -ge 2 ] || die "--upload-dir 缺少目录"; upload_dir=$2; shift 2 ;;
        --upload-dir=*) upload_dir=${1#*=}; shift ;;
        --reset-db) reset_db=1; shift ;;
        --no-db) manage_db=0; shift ;;
        --no-build) build=0; shift ;;
        -h|--help) usage; exit 0 ;;
        *) echo "未知选项: $1" >&2; usage >&2; exit 2 ;;
    esac
done

if [ "$reset_db" -eq 1 ] && [ "$manage_db" -eq 0 ]; then
    die "--reset-db 不能与 --no-db 同时使用"
fi

if [ "$manage_db" -eq 1 ]; then
    command -v docker >/dev/null 2>&1 || die "未找到 docker；请先启动 Docker Desktop 或使用 --no-db"
    docker compose -f "$COMPOSE" up -d db
    status=""
    i=0
    while [ "$i" -lt 30 ]; do
        status=$(docker inspect -f '{{.State.Health.Status}}' "$DB_CONTAINER" 2>/dev/null || true)
        [ "$status" = "healthy" ] && break
        i=$((i + 1))
        sleep 1
    done
    [ "$status" = "healthy" ] || echo "警告: 测试库健康检查未完成，服务仍会尝试连接 $db_url" >&2
fi

if [ "$reset_db" -eq 1 ]; then
    "$HERE/db-reset.sh"
fi

export PORT="$port"
export DATABASE_URL="$db_url"
export JWT_SECRET="${JWT_SECRET:-change-me-in-production-0123456789abcdef0123456789abcdef}"
export UPLOAD_DIR="$upload_dir"
export IMAGE_URL_PREFIX="${IMAGE_URL_PREFIX:-/images}"

mkdir -p "$UPLOAD_DIR"

if [ "$build" -eq 1 ]; then
    cargo build --profile "$profile" --manifest-path "$MANIFEST"
fi

bin="$HERE/app/target/$target/aa-check-backend"
[ -x "$bin" ] || die "找不到后端二进制: $bin（去掉 --no-build 可重新构建）"

echo "Rust backend  : http://localhost:$PORT" >&2
echo "Database      : $DATABASE_URL" >&2
echo "Upload dir    : $UPLOAD_DIR" >&2
exec "$bin"
