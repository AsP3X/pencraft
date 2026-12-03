#!/usr/bin/env bash
# Builds Quill for macOS: one app for Apple Silicon and Intel Macs, in a
# disk image.
#
# Writes to app/target/installer:
#   quill-<version>-macos-universal.dmg      Quill.app and a link to Applications;
#                                            the app's update card downloads this.
#                                            It holds a hidden copy of the app under
#                                            its old name too: see below.
#
# The version comes from app/Cargo.toml. Needs a Mac with Xcode's command line
# tools (lipo, codesign, hdiutil) and rustup.
#
# Signing. With QUILL_SIGN_IDENTITY set to a "Developer ID Application: ..."
# identity from a keychain, the app and the disk image are signed with it and
# the hardened runtime, and the disk image is notarised and stapled, so a
# downloaded copy starts without a Gatekeeper warning. Notarising needs one of:
#   QUILL_NOTARY_PROFILE                  a profile saved with
#                                            `xcrun notarytool store-credentials`
#   QUILL_NOTARY_KEY, QUILL_NOTARY_KEY_ID, QUILL_NOTARY_ISSUER
#                                            an App Store Connect API key: the
#                                            path of the .p8 file, its key ID
#                                            and the issuer ID
# Without QUILL_SIGN_IDENTITY the app is signed "ad hoc": that is what lets
# it run on Apple Silicon at all, but Gatekeeper stops the first start of a
# downloaded copy. See docs/RELEASING.md.
set -euo pipefail
cd "$(dirname "$0")/../app"

version=$(sed -n 's/^version *= *"\(.*\)"/\1/p' Cargo.toml | head -n 1)
if [ -z "$version" ]; then
  echo "app/Cargo.toml has no version." >&2
  exit 1
fi
# The oldest macOS the app is built to start on.
export MACOSX_DEPLOYMENT_TARGET=11.0

echo "Building quill $version (release) for Apple Silicon and Intel"
rustup target add aarch64-apple-darwin x86_64-apple-darwin
cargo build --release --locked --target aarch64-apple-darwin
cargo build --release --locked --target x86_64-apple-darwin

out=target/installer
work=target/macos-bundle
rm -rf "$work"
mkdir -p "$out" "$work/Quill.app/Contents/MacOS"
# Files of other versions would end up in a release. Start clean.
rm -f "$out"/*.dmg

lipo -create -output "$work/Quill.app/Contents/MacOS/quill" \
  target/aarch64-apple-darwin/release/quill \
  target/x86_64-apple-darwin/release/quill
sed "s/@VERSION@/$version/g" ../installer/Info.plist > "$work/Quill.app/Contents/Info.plist"
# The icon Info.plist names (CFBundleIconFile). design/icon/build.sh draws it.
mkdir -p "$work/Quill.app/Contents/Resources"
cp ../installer/Quill.icns "$work/Quill.app/Contents/Resources/Quill.icns"
identity="${QUILL_SIGN_IDENTITY:-}"
if [ -n "$identity" ]; then
  echo "Signing with $identity"
  # Notarising refuses an app without the hardened runtime and a timestamp.
  codesign --force --options runtime --timestamp --sign "$identity" "$work/Quill.app"
else
  echo "QUILL_SIGN_IDENTITY is not set: signing ad hoc. Gatekeeper will stop a downloaded copy." >&2
  codesign --force --sign - "$work/Quill.app"
fi
codesign --verify --strict "$work/Quill.app"

# Copies from before the rename update by taking a bundle named like the old
# app out of the image. This is the same signed app under that name, hidden so
# nobody sees two apps in the window. ditto keeps the flag on the installed
# copy; the app renames it to Quill.app at its first start and clears the flag.
ditto "$work/Quill.app" "$work/Pencraft.app"  # Transition (old name): remove in the cleanup release.
chflags hidden "$work/Pencraft.app"  # Transition (old name): remove in the cleanup release.
codesign --verify --strict "$work/Pencraft.app"  # Transition (old name): remove in the cleanup release.

# The name must end in .dmg: app/src/update.rs looks for that.
image="$out/quill-$version-macos-universal.dmg"
ln -s /Applications "$work/Applications"
hdiutil create -volname "Quill $version" -srcfolder "$work" -ov -format UDZO "$image"

if [ -n "$identity" ]; then
  codesign --force --timestamp --sign "$identity" "$image"
  if [ -n "${QUILL_NOTARY_PROFILE:-}" ]; then
    notary=(--keychain-profile "$QUILL_NOTARY_PROFILE")
  elif [ -n "${QUILL_NOTARY_KEY:-}" ] && [ -n "${QUILL_NOTARY_KEY_ID:-}" ] && [ -n "${QUILL_NOTARY_ISSUER:-}" ]; then
    notary=(--key "$QUILL_NOTARY_KEY" --key-id "$QUILL_NOTARY_KEY_ID" --issuer "$QUILL_NOTARY_ISSUER")
  else
    # A signed image that is not notarised is stopped just like an unsigned one.
    echo "QUILL_SIGN_IDENTITY is set but there is nothing to notarise with." >&2
    echo "Set QUILL_NOTARY_PROFILE, or QUILL_NOTARY_KEY, QUILL_NOTARY_KEY_ID and QUILL_NOTARY_ISSUER." >&2
    exit 1
  fi
  echo "Notarising $image (Apple usually takes a few minutes)"
  # Apple answers "Invalid" with exit code 0 on some versions: read the status.
  result=$(xcrun notarytool submit "$image" "${notary[@]}" --wait --output-format json)
  echo "$result"
  id=$(printf '%s' "$result" | sed -n 's/.*"id" *: *"\([^"]*\)".*/\1/p' | head -n 1)
  if ! printf '%s' "$result" | grep -q '"status" *: *"Accepted"'; then
    [ -n "$id" ] && xcrun notarytool log "$id" "${notary[@]}" >&2 || true
    echo "Apple did not accept the disk image." >&2
    exit 1
  fi
  xcrun stapler staple "$image"
  xcrun stapler validate "$image"
  # What Gatekeeper itself says about the app in the image.
  spctl --assess --type execute --verbose=2 "$work/Quill.app"
fi

lipo -archs "$work/Quill.app/Contents/MacOS/quill"
ls -lh "$image"
