#!/usr/bin/env bash
set -euo pipefail
exec python3 "$(dirname "$0")/daytona_check.py" "$@"
