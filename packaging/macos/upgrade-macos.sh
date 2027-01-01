#!/usr/bin/env bash
# Simulate Finder's replace operation in a private Applications directory.
set -euo pipefail
previous=build/upgrade/previous.dmg
if [[ ${KEHPT_UPGRADE_BASELINE:-rc1} == rc3 ]]; then previous=build/upgrade/previous-rc3.dmg; fi
if [[ ${KEHPT_UPGRADE_BASELINE:-rc1} == rc4 ]]; then previous=build/upgrade/previous-rc4.dmg; fi
if [[ ${KEHPT_UPGRADE_BASELINE:-rc1} == rc9 ]]; then previous=build/upgrade/previous-rc9.dmg; fi
if [[ ${KEHPT_UPGRADE_BASELINE:-rc1} == rc10 ]]; then previous=build/upgrade/previous-rc10.dmg; fi
if [[ ${KEHPT_UPGRADE_BASELINE:-rc1} == rc11 ]]; then previous=build/upgrade/previous-rc11.dmg; fi
trial=$(mktemp -d)
app="$trial/Applications/Kehpt.app"
export KEHPT_UPGRADE_PROJECT="$trial/Client shoot"
export KEHPT_TEST_PACKAGE="$app/Contents/MacOS"
mkdir "$trial/Applications" "$KEHPT_UPGRADE_PROJECT" "$trial/mount"
install_image() {
  local image="$1"
  hdiutil attach -readonly -nobrowse -mountpoint "$trial/mount" "$image"
  trap 'hdiutil detach "$trial/mount"' EXIT
  codesign --verify --deep --strict "$trial/mount/Kehpt.app"
  ditto "$trial/mount/Kehpt.app" "$app"
  hdiutil detach "$trial/mount"
  trap - EXIT
  codesign --verify --deep --strict "$app"
}
for phase in initial upgrade rollback reinstall; do
  case "$phase" in
    initial) install_image "$previous" ;;
    upgrade)
      mv "$app" "$trial/Original.app"
      install_image build/upgrade/candidate.dmg
      ;;
    rollback)
      mv "$app" "$trial/Candidate.app"
      mv "$trial/Original.app" "$app"
      ;;
    reinstall)
      mv "$app" "$trial/Original.app"
      install_image build/upgrade/candidate.dmg
      ;;
  esac
  "$KEHPT_TEST_PACKAGE/kehpt-desktop" --test-window
  KEHPT_UPGRADE_PHASE="$phase" build/upgrade/check --ignored --nocapture
done
mv "$app" "$trial/Removed.app"
test ! -e "$app"
test -s "$KEHPT_UPGRADE_PROJECT/shoot/photo.dng"
test -s "$KEHPT_UPGRADE_PROJECT/shoot/.kehpt.db"
test -s "$KEHPT_UPGRADE_PROJECT/library/catalog.sqlite3"
