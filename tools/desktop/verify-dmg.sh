#!/usr/bin/env bash
# The newly created disk image can be locked briefly. Retry only that condition.
set -euo pipefail
for attempt in 1 2 3 4; do
  if output=$(hdiutil verify "$1" 2>&1); then
    printf '%s\n' "$output"
    exit 0
  else
    status=$?
  fi
  printf '%s\n' "$output" >&2
  if [[ "$output" != *"Resource temporarily unavailable"* || "$attempt" == 4 ]]; then
    exit "$status"
  fi
  sleep "$attempt"
done
