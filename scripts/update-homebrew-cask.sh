#!/bin/sh
# Points packaging/homebrew/vento.rb at a published release: the version from
# the argument (or crates/vento/Cargo.toml) and the sha256 of its
# vento-<version>-macos-arm64.dmg from that release's SHA256SUMS.txt, which
# scripts/release-macos.sh writes next to the disk image. Fails, leaving the
# cask unchanged, when the release or its checksum line is not there yet;
# the signed 0.4.0 release the cask waits for will land the same way.
# See "Homebrew cask" in BUILDING.md for testing and submitting it.
set -eu

root=$(cd "$(dirname "$0")/.." && pwd)
cd "$root"

if [ $# -gt 1 ]; then
	echo "usage: scripts/update-homebrew-cask.sh [VERSION]" >&2
	exit 1
fi
version=${1:-$(sed -n 's/^version = "\(.*\)"$/\1/p' crates/vento/Cargo.toml | head -n 1)}
cask=packaging/homebrew/vento.rb
dmg="vento-$version-macos-arm64.dmg"
sums_url="https://github.com/fathialamre/vento/releases/download/v$version/SHA256SUMS.txt"

if ! sums=$(curl -fsSL "$sums_url"); then
	echo "update-homebrew-cask.sh: no release v$version at $sums_url" >&2
	exit 1
fi
sha=$(printf '%s\n' "$sums" | awk -v f="$dmg" '$2 == f { print $1 }')
case $sha in
	????????????????????????????????????????????????????????????????)
		;;
	*)
		echo "update-homebrew-cask.sh: $dmg not in v$version's SHA256SUMS.txt" >&2
		exit 1
		;;
esac

tmp=$(mktemp)
trap 'rm -f "$tmp"' EXIT
sed -e "s/^  version \".*\"$/  version \"$version\"/" \
	-e "s/^  sha256 \".*\"$/  sha256 \"$sha\"/" "$cask" >"$tmp"
grep -q "^  version \"$version\"$" "$tmp"
grep -q "^  sha256 \"$sha\"$" "$tmp"
mv "$tmp" "$cask"
trap - EXIT

echo "$cask: $version $sha"
echo "Test it on a Mac and open the homebrew-cask pull request; see BUILDING.md."
