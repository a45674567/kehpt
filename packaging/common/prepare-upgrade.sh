#!/usr/bin/env bash
# Keep the published baseline independent of the next release manifest.
set -euo pipefail
out=build/upgrade
mkdir -p "$out"
case "$(uname -s)" in
  Darwin)
    file=Kehpt-macOS-arm64.dmg
    rc11=e907e83c8991a849ee6c4d1c709c8ac9cd80c2bf5d50cb743d11552981746d42
    rc10=8da677a97bc8db00f298bca24e62a3557c0151bb7c4c3e1256c669f3e05af212
    rc9=051032995cb7535be452ded5c97802c1b6ccc5b1b2d174585862112e0533246f
    rc4=7adbac391c459c85851c3806d12caf143a963f5172015b94af86198c29cc95be
    rc3=1e77cf92146d42b6a13d9ebe2dce69782743f5d7d5d190e50eaf5d84ac350284
    expected=64ca0d896530d151a04f72d51037e1ac453f9378c748180a0a7a8c5b2b4ecf19
    ;;
  Linux)
    file=Kehpt-Linux-amd64.deb
    rc11=5f604236dc06f799301b02e3b1762361cbf1d50e1625a89af7f6ec8db1d26206
    rc10=d5e7b69a4513e499592547a279ac1197d532220a63ee6fe492fcd9b9d5dbff04
    rc9=092a2f5789d444b8d7704a0abedb18eb9074bb3ca2bf08ccff7dac41f519bec4
    rc4=24d0cd80431fa048c5bf96bbd5d25c5cfca4204c58c789d6a11bd154ac58916e
    rc3=1b022da4f5cbb92853dc97bac5d7345a16e7fb6aeb750a8d78aafe58786a487e
    expected=b93c5e0a71aab4085097a8f314f3cb0da8062b626c164a8b9783f49156f3c2ae
    ;;
  MINGW*|MSYS*)
    file=Kehpt-Windows-x64.exe
    rc11=c9089ba725cf7ea80ca0cdeebeac4764e91225ecc1d367f9bc7b7be053a8ff47
    rc10=042cd36f45bb697687bdd88ff822c1c1ef240f6a4f47a44a9828862cb497f511
    rc9=1f6bac5422e85b7187e835e7a7d8e57cff55fbee2cd25826bd8ffdbbcb2759f7
    rc4=63fa6059181b2d97f5b94da8c2888ffc433b857a87276d999d3dec0d496288f8
    rc3=b961266d705fa0317ce13749c9ef7c438237a0eea1c43d94aa2a1def4c1891d4
    expected=fd226144960964392db63b2c41aa4a61f99123f1a09925250b5b2f2731addc6f
    ;;
  *) exit 1 ;;
esac
ext=${file##*.}
verify_baseline() {
  local version="$1" expected="$2" baseline="$3"
  if [[ ! -f "$baseline" ]]; then
    curl -fsSL --retry 3 --proto '=https' --proto-redir '=https' \
      "https://github.com/a45674567/kehpt/releases/download/desktop-v0.5.0-rc.$version/$file" -o "$baseline"
  fi
  if command -v sha256sum >/dev/null; then
    echo "$expected  $baseline" | sha256sum -c -
  else
    echo "$expected  $baseline" | shasum -a 256 -c -
  fi
}
verify_baseline 1 "$expected" "$out/previous.$ext"
verify_baseline 3 "$rc3" "$out/previous-rc3.$ext"
verify_baseline 4 "$rc4" "$out/previous-rc4.$ext"
verify_baseline 9 "$rc9" "$out/previous-rc9.$ext"
verify_baseline 10 "$rc10" "$out/previous-rc10.$ext"
verify_baseline 11 "$rc11" "$out/previous-rc11.$ext"
cp "build/installers/$file" "$out/candidate.$ext"
stage_check() {
  local suite="$1" target="$2" harness
  harness=$(cargo test --release --locked --offline --workspace --test "$suite" --no-run --message-format=json |
    jq -r --arg name "$suite" 'select(.target.name==$name and .executable!=null) | .executable' | tr -d '\r')
  if [[ $ext == exe ]]; then
    harness=$(cygpath -u "$harness")
    cp "$harness" "$out/$target.exe"
  else
    install -m 755 "$harness" "$out/$target"
  fi
}
stage_check upgrade check
if [[ $ext == deb ]]; then
  stage_check installed installed
  stage_check workflows workflows
fi
