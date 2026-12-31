# Peregrine app icon

The original full-bleed [engraving](peregrine.png) is AI-generated artwork for Kehpt. The [small vector](kehpt.svg) simplifies the eye, beak and feathers for the browser and 16–32 px launchers. The [one-colour silhouette](kehpt-symbolic.svg) lets the macOS menu bar and Linux desktop apply their own tint.

Run from the repository root with Node.js and Inkscape 1.4 when changing any of the three sources.

```sh
node kehpt-native/assets/app-icon/export.mjs
cargo test --locked -p kehpt-desktop --all-targets
```

Commit the regenerated PNGs, Windows ICO and [web favicon](../../../kehpt/ui/favicon.svg) together. Normal builds use the checked-in files.

The [Mac icon builder](../../examples/mac_icon.rs) adds the Dock inset once and emits the regular and Retina sizes for `iconutil`. Leave the source tile full bleed. The [Windows resource build](../../build.rs) and [installer](../../../packaging/windows/windows.iss) use the same ICO. The [Linux package](../../../packaging/linux/linux.sh) installs the PNG and SVG variants in the hicolor theme.
