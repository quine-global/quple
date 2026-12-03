# Quple's icon

A Q whose tail is a phone handset, white on Quple's blue fading to Quine's
purple. The SVGs are the sources; the PNGs, `.icns` and `.ico` are
rendered from them:

- `quple-ios.svg`: full-bleed square (iOS rounds the corners) →
  `mobile/ios/QupleMobile/Images.xcassets/AppIcon.appiconset/AppIcon-1024.png`
  (opaque: flatten the alpha), which is also the AltStore listing's icon.
- `quple-desktop.svg`: macOS-style rounded tile with a margin →
  `desktop/src-tauri/icons/` (32, 128, 256, 512 px PNGs, `icon.ico`, and
  `icon.icns` via `iconutil`), which the Flatpak installs too.

Render at 1024×1024 with headless Chrome:

    "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome" --headless \
      --hide-scrollbars --window-size=1024,1024 --default-background-color=00000000 \
      --screenshot=out.png "file://$PWD/quple-ios.svg"
