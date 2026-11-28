#!/bin/sh
set -eu

docker exec aacheck-rusttest-db pg_dump \
    --data-only --no-owner --no-acl -U aacheck_rusttest aacheck_rusttest \
    | grep -v '^\\restrict ' | grep -v '^\\unrestrict '
