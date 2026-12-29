#!/bin/sh
# SPDX-FileCopyrightText: 2026 Mohamed Hammad <Mohamed.Hammad@SpacecraftSoftware.org>
# SPDX-License-Identifier: GPL-3.0-or-later
#
# Builds dist/wiremix-<version>.tar.gz from a commit and writes its checksum
# into the three package definitions. The version comes from Cargo.toml.
#
# The same source always gives the same archive: it holds no commit id and a
# fixed date, and leaves out the package definitions, which hold the checksum
# (see .gitattributes). Needs git, gzip and nix.
#
# Usage: sh scripts/release-archive.sh [<commit>] [--check]
#   --check  only fail if the package definitions hold another checksum

set -eu

ref=HEAD
check=0
for arg; do
	case $arg in
	--check) check=1 ;;
	*) ref=$arg ;;
	esac
done

version=$(git show "$ref:Cargo.toml" | sed -n 's/^version = "\(.*\)"/\1/p' | head -n 1)
archive=dist/wiremix-$version.tar.gz
mkdir -p dist
git archive --format=tar --mtime='1980-01-01T00:00:00Z' \
	--prefix="wiremix-$version/" "$ref^{tree}" | gzip -n -9 >"$archive"

hex=$(sha256sum "$archive" | cut -d ' ' -f 1)
sri=$(nix hash convert --hash-algo sha256 --to sri "$hex")
nix32=$(nix hash convert --hash-algo sha256 --to nix32 "$hex")
printf '%s\n%s\n%s\n%s\n' "$archive" "$hex" "$sri" "$nix32"

if [ "$check" = 1 ]; then
	if grep -q "$hex" packaging/PKGBUILD &&
		grep -q "$sri" packaging/default.nix &&
		grep -q "$nix32" packaging/guix.scm; then
		exit 0
	fi
	echo '[ERROR] packaging/ holds another checksum' >&2
	exit 1
fi

sed -i "s|^pkgver=.*|pkgver=$version|; s|^sha256sums=.*|sha256sums=('$hex')|" \
	packaging/PKGBUILD
sed -i "s|version = \"[0-9.]*\";|version = \"$version\";|; s|hash = \"sha256-[^\"]*\";|hash = \"$sri\";|" \
	packaging/default.nix
sed -i "s|(version \"[0-9.]*\")|(version \"$version\")|; s|(base32 \"[0-9a-z]*\")|(base32 \"$nix32\")|" \
	packaging/guix.scm
