#!/bin/sh
set -eu

DB_CONTAINER=aacheck-rusttest-db
DB_USER=aacheck_rusttest
DB_NAME=aacheck_rusttest
HERE=$(cd "$(dirname "$0")" && pwd)

docker exec "$DB_CONTAINER" psql -v ON_ERROR_STOP=1 -U "$DB_USER" -d "$DB_NAME" \
    -c 'DROP SCHEMA public CASCADE; CREATE SCHEMA public;'
docker exec -i "$DB_CONTAINER" psql -v ON_ERROR_STOP=1 -U "$DB_USER" -d "$DB_NAME" \
    -f - < "$HERE/seed.sql"

rm -rf "$HERE/test-uploads"
mkdir -p "$HERE/test-uploads"
