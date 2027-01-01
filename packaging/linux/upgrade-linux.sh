#!/usr/bin/env bash
# Only run inside the disposable Ubuntu container with the trial files mounted.
set -euo pipefail
test -f /.dockerenv
test -x /trial/check
export DEBIAN_FRONTEND=noninteractive
check_no_python() {
  if command -v python || command -v python3; then
    echo "The clean desktop test requires a Python-free image." >&2
    exit 1
  fi
}
previous=/trial/previous.deb
if [[ ${KEHPT_UPGRADE_BASELINE:-rc1} == rc3 ]]; then previous=/trial/previous-rc3.deb; fi
if [[ ${KEHPT_UPGRADE_BASELINE:-rc1} == rc4 ]]; then previous=/trial/previous-rc4.deb; fi
if [[ ${KEHPT_UPGRADE_BASELINE:-rc1} == rc9 ]]; then previous=/trial/previous-rc9.deb; fi
if [[ ${KEHPT_UPGRADE_BASELINE:-rc1} == rc10 ]]; then previous=/trial/previous-rc10.deb; fi
if [[ ${KEHPT_UPGRADE_BASELINE:-rc1} == rc11 ]]; then previous=/trial/previous-rc11.deb; fi
check_no_python
apt-get update -qq -o APT::Update::Error-Mode=any
apt-get install -y --no-install-recommends xvfb xauth libxkbcommon-x11-0 libgl1-mesa-dri "$previous"
useradd --create-home --shell /bin/bash photographer
export KEHPT_UPGRADE_PROJECT=/home/photographer/project
export KEHPT_TEST_PACKAGE=/usr/lib/kehpt
install -d -o photographer -g photographer "$KEHPT_UPGRADE_PROJECT"
install -m 755 /trial/check /usr/local/bin/check-upgrade
for phase in initial upgrade rollback reinstall; do
  case "$phase" in
    initial) ;;
    upgrade|reinstall) apt-get install -y --no-install-recommends /trial/candidate.deb ;;
    rollback) apt-get install -y --no-install-recommends --allow-downgrades "$previous" ;;
  esac
  check_no_python
  test -f /usr/share/applications/kehpt.desktop
  if [[ $phase == upgrade || $phase == reinstall || ${KEHPT_UPGRADE_BASELINE:-rc1} != rc1 ]]; then
    test "$(readlink -f /usr/bin/kehpt)" = "$KEHPT_TEST_PACKAGE/kehpt"
    runuser -u photographer -- kehpt --version
  else
    test ! -L /usr/bin/kehpt
  fi
  runuser -u photographer -- xvfb-run -a "$KEHPT_TEST_PACKAGE/kehpt-desktop" --test-window
  if [[ $phase == upgrade ]]; then
    for suite in installed workflows; do
      install -m 755 "/trial/$suite" "/usr/local/bin/check-$suite"
      runuser -u photographer -- "check-$suite" --include-ignored
    done
  fi
  runuser -u photographer -- env KEHPT_UPGRADE_PHASE="$phase" check-upgrade --ignored --nocapture
done
apt-get purge -y kehpt
test ! -e /usr/share/applications/kehpt.desktop
test ! -L /usr/bin/kehpt
test ! -e "$KEHPT_TEST_PACKAGE/kehpt-desktop"
test ! -e "$KEHPT_TEST_PACKAGE/kehpt"
test ! -e "$KEHPT_TEST_PACKAGE/libraw_r.so"
test -s "$KEHPT_UPGRADE_PROJECT/shoot/photo.dng"
test -s "$KEHPT_UPGRADE_PROJECT/shoot/.kehpt.db"
test -s "$KEHPT_UPGRADE_PROJECT/library/catalog.sqlite3"
check_no_python
