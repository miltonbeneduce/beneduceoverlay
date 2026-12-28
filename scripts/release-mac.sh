#!/bin/bash
# Builds the zip for a GitHub release on a Mac: the app for Intel and Apple processors, with the
# history window inside, the licences and the readme.
# Usage: scripts/release-mac.sh
set -euo pipefail
root=$(cd "$(dirname "$0")/.." && pwd)
cd "$root"

version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
target="$root/target/dist"
folder="$target/BeneduceOverlay-$version-mac"
app="$folder/Beneduce Overlay.app"
companion="$app/Contents/Helpers/Beneduce Companion.app"
packaging="$root/packaging/mac"

# Without the replacements, the programs would contain the folders of whoever builds them, and with
# them their user name.
export MACOSX_DEPLOYMENT_TARGET=12.0
cargo_home=${CARGO_HOME:-$HOME/.cargo}
separator=$'\x1f'
CARGO_ENCODED_RUSTFLAGS="--remap-path-prefix=$cargo_home=cargo"
CARGO_ENCODED_RUSTFLAGS+="$separator--remap-path-prefix=$(rustc --print sysroot)=rust"
CARGO_ENCODED_RUSTFLAGS+="$separator--remap-path-prefix=$root=."
export CARGO_ENCODED_RUSTFLAGS
export CFLAGS="-ffile-prefix-map=$cargo_home=cargo -ffile-prefix-map=$root=."

read -ra processors <<< "${PROCESSORS:-aarch64-apple-darwin x86_64-apple-darwin}"
rustup target add "${processors[@]}"
for processor in "${processors[@]}"; do
    cargo build --release --locked --target "$processor" --target-dir "$target" -p overlay -p companion
done

rm -rf "$folder" "$folder.zip"
for bundle in "$app" "$companion"; do
    mkdir -p "$bundle/Contents/MacOS" "$bundle/Contents/Resources"
done
join() { # name, bundle
    local programs=()
    for processor in "${processors[@]}"; do programs+=("$target/$processor/release/$1"); done
    lipo -create "${programs[@]}" -output "$2/Contents/MacOS/$1"
    if grep -qaF "$HOME" "$2/Contents/MacOS/$1"; then
        echo "$1 contains the folder $HOME" >&2
        exit 1
    fi
}
join beneduce-overlay "$app"
join beneduce-companion "$companion"
sed "s/VERSION/$version/" "$packaging/overlay.plist" > "$app/Contents/Info.plist"
sed "s/VERSION/$version/" "$packaging/companion.plist" > "$companion/Contents/Info.plist"

cargo run --quiet --locked --target-dir "$target" -p companion --example icon -- "$target/icon.iconset"
iconutil --convert icns "$target/icon.iconset" --output "$app/Contents/Resources/icon.icns"
cp "$app/Contents/Resources/icon.icns" "$companion/Contents/Resources/"

# Without a paid certificate of Apple, the signature only says that nothing was changed. The inner
# app comes first, because the outer signature covers it.
identity=${SIGNING_IDENTITY:--}
codesign --force --sign "$identity" "$companion"
codesign --force --sign "$identity" --entitlements "$packaging/overlay.entitlements" "$app"
codesign --verify --deep --strict "$app"

cp LICENSE NOTICE.md README.md "$packaging/Install on a Mac.txt" "$folder"
cp -R docs "$folder"
python3 scripts/licences.py "$folder/THIRD-PARTY.txt"
cp assets/selawik/LICENSE.txt "$folder/FONT-LICENSE.txt"

ditto -c -k --keepParent "$folder" "$folder.zip"
echo "$folder.zip ($(du -h "$folder.zip" | cut -f1 | tr -d ' '))"
shasum -a 256 "$folder.zip"
