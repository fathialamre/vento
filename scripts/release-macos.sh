#!/bin/sh
# Builds the release zip published on GitHub: Vento.app plus the licence files,
# in target/release-zip/vento-<version>-macos-arm64.zip. Needs cargo-about
# (cargo install cargo-about --locked --features cli) for the third-party notices.
#
# The app and the disk image are signed with a Developer ID, notarized by Apple
# and stapled, so they open with no Gatekeeper warning. That needs the Developer
# ID Application certificate in the login keychain and a notarytool profile:
#   xcrun notarytool store-credentials vento-notary --apple-id <id> --team-id <team>
# VENTO_SIGN_IDENTITY and VENTO_NOTARY_PROFILE choose others.
set -eu

sign_identity=${VENTO_SIGN_IDENTITY:-Developer ID Application}
notary_profile=${VENTO_NOTARY_PROFILE:-vento-notary}

# Sends a file to Apple's notary service and waits. Anything but Accepted
# prints Apple's log for the submission and stops the release.
notarize() {
	result=$(xcrun notarytool submit "$1" --keychain-profile "$notary_profile" \
		--wait --output-format json) || {
		echo "release-macos.sh: notarytool could not submit $1" >&2
		exit 1
	}
	id=$(printf '%s' "$result" | sed -n 's/.*"id":"\([^"]*\)".*/\1/p')
	status=$(printf '%s' "$result" | sed -n 's/.*"status":"\([^"]*\)".*/\1/p')
	if [ "$status" != "Accepted" ]; then
		echo "release-macos.sh: notarization of $1 ended as '$status'" >&2
		[ -n "$id" ] && xcrun notarytool log "$id" --keychain-profile "$notary_profile" >&2
		exit 1
	fi
	echo "notarized $(basename "$1") ($id)"
}

# Stops unless Gatekeeper accepts the file as notarized.
gatekeeper_ok() {
	verdict=$(spctl -a -vv "$@" 2>&1) || true
	case "$verdict" in
	*"source=Notarized Developer ID"*) ;;
	*)
		echo "release-macos.sh: Gatekeeper does not accept it as notarized:" >&2
		echo "$verdict" >&2
		exit 1
		;;
	esac
}

root=$(cd "$(dirname "$0")/.." && pwd)
cd "$root"

if [ "$(uname -m)" != "arm64" ]; then
	echo "release-macos.sh: build the release on an Apple Silicon Mac" >&2
	exit 1
fi

version=$(sed -n 's/^version = "\(.*\)"$/\1/p' crates/vento/Cargo.toml | head -n 1)
name="vento-$version"
out=target/release-zip
stage="$out/$name"
zip="$name-macos-arm64.zip"

scripts/bundle-macos.sh >/dev/null
app=target/bundle/Vento.app

codesign --force --options runtime --timestamp --sign "$sign_identity" "$app"
codesign --verify --strict --deep "$app"
mkdir -p "$out"
rm -f "$out/notarize-app.zip"
ditto -c -k --keepParent "$app" "$out/notarize-app.zip"
notarize "$out/notarize-app.zip"
rm -f "$out/notarize-app.zip"
xcrun stapler staple -q "$app"
gatekeeper_ok -t exec "$app"

rm -rf "$stage" "$out/$zip"
mkdir -p "$stage"
ditto "$app" "$stage/Vento.app"
cp LICENSE "$stage/LICENSE"
cp crates/vento/ui/icons/LICENSE-tabler "$stage/LICENSE-tabler"
cargo about generate --fail about.hbs >"$stage/THIRD-PARTY-NOTICES.txt"

# cargo-about lists Rust crates only. libwebp-sys builds Google's libwebp C
# library into the app, so that library's own licence goes in as well.
webp=$(cargo metadata --format-version 1 --locked |
	grep -o '"manifest_path":"[^"]*/libwebp-sys-[^"/]*/Cargo.toml"' | head -n 1 |
	sed 's|^"manifest_path":"\(.*\)/Cargo.toml"$|\1|')
if [ -z "$webp" ] || [ ! -f "$webp/vendor/COPYING" ]; then
	echo "release-macos.sh: libwebp's COPYING not found" >&2
	exit 1
fi
{
	printf '\n--------------------------------------------------------------------------------\n'
	printf 'libwebp licence (BSD-3-Clause)\n\nUsed by:\n'
	printf '  - libwebp, the C library built into %s\n\n' "$(basename "$webp")"
	cat "$webp/vendor/COPYING"
} >>"$stage/THIRD-PARTY-NOTICES.txt"

# Crash reports from this build are symbolicated with its dSYM; keep it next
# to the zip (it is not published).
rm -rf "$out/$name.dSYM"
ditto target/release/vento.dSYM "$out/$name.dSYM"

(cd "$out" && ditto -c -k --norsrc --noextattr --noacl --keepParent "$name" "$zip")

# The disk image people download: the same files, a link to Applications to
# drag the app onto, and the app icon on the volume. The updater keeps using
# the zip.
dmg="$name-macos-arm64.dmg"
dmgstage="$out/dmg"
rm -rf "$dmgstage" "$out/$dmg"
mkdir -p "$dmgstage"
ditto "$stage" "$dmgstage"
ln -s /Applications "$dmgstage/Applications"
cp crates/vento/assets/vento.icns "$dmgstage/.VolumeIcon.icns"
# The volume's custom-icon flag only sticks when set on the mounted volume,
# so the image is made writable first and compressed after.
rw="$out/$name-rw.dmg"
rm -f "$rw"
hdiutil create -quiet -volname "Vento $version" -srcfolder "$dmgstage" -fs HFS+ -format UDRW "$rw"
mount=$(mktemp -d)
hdiutil attach -quiet -nobrowse -noautoopen -mountpoint "$mount" "$rw"
SetFile -a C "$mount"
hdiutil detach -quiet "$mount"
rmdir "$mount"
hdiutil convert -quiet "$rw" -format UDZO -imagekey zlib-level=9 -o "$out/$dmg"
rm -rf "$dmgstage" "$rw"
codesign --force --timestamp --sign "$sign_identity" "$out/$dmg"
notarize "$out/$dmg"
xcrun stapler staple -q "$out/$dmg"
gatekeeper_ok -t open --context context:primary-signature "$out/$dmg"

# The updater installs from the zip, so the app inside it must carry its
# notarization ticket too.
check=$(mktemp -d)
ditto -x -k "$out/$zip" "$check"
xcrun stapler validate -q "$check/$name/Vento.app" || {
	echo "release-macos.sh: the app in $zip has no notarization ticket" >&2
	exit 1
}
rm -rf "$check"

# Checksums the in-app updater verifies the download against; published next
# to the zip and the disk image.
(cd "$out" && shasum -a 256 "$zip" "$dmg" >SHA256SUMS.txt)

echo "$out/$zip"
echo "$out/$dmg"
echo "$out/SHA256SUMS.txt"
