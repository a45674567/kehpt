#!/usr/bin/env bash
# Newly created images can briefly remain locked by macOS disk services.
# Never retry a checksum, signature or format error.
set -euo pipefail
image=${1:?Pass the path to the completed disk image}
for delay in 1 2 4 0; do
  if output=$(LC_ALL=C hdiutil verify "$image" 2>&1); then
    printf '%s\n' "$output"
    exit 0
  else
    status=$?
  fi
  printf '%s\n' "$output" >&2
  if [[ $delay == 0 || $output != *"Resource temporarily unavailable"* ]]; then
    exit "$status"
  fi
  sleep "$delay"
done
