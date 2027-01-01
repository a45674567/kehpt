# Desktop packaging

Run the scripts from the repository root. The [native CI job](../.github/workflows/tests.yml) is the reference for system dependencies, ordering and upgrade checks. Build each installer on its target OS.

## Shared steps

```sh
cargo build --locked --release -p kehpt -p kehpt-desktop
bash script/rust/package_native.sh
bash packaging/common/notices.sh
bash packaging/common/raw.sh
```

The [engine staging script](../script/rust/package_native.sh) gathers dependency licenses and checks the standalone CLI. [Notices](common/notices.sh) prepares the desktop license bundle. [RAW setup](common/raw.sh) verifies the LibRaw source archive, adds the camera white balance and RAW frame helpers and builds the shared library on macOS and Linux. Windows finishes the library build in PowerShell.

## Platform entry points

| Target | Run from the root | What to check |
| --- | --- | --- |
| macOS | [`bash packaging/macos/macos.sh`](macos/macos.sh) | The script generates the iconset, signs the app locally and [checks the mounted DMG](macos/verify-dmg.sh). |
| Windows | [`./packaging/windows/windows.ps1`](windows/windows.ps1) | PowerShell builds LibRaw, calls [Inno Setup](windows/windows.iss) and checks the installed app and icon. |
| Linux | [`bash packaging/linux/linux.sh`](linux/linux.sh) | The script builds and unpacks the DEB, checks glibc requirements and compares launcher artwork. |
| AppImage | [`bash packaging/linux/appimage.sh`](linux/appimage.sh) after the DEB | Run [the Fedora check](linux/test-appimage.sh) with Docker. |
| Docker | [`bash packaging/docker/package.sh`](docker/package.sh) after the DEB | The image uses the unpacked Linux engine. [Container tests](docker/test.sh) exercise offline workflows. |

See [icon sources](../kehpt-native/assets/app-icon), [upgrade baselines](common/prepare-upgrade.sh) and the [release checklist](../docs/release-checklist.md). Building locally does not publish anything.
