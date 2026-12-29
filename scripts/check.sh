#!/bin/sh
# SPDX-FileCopyrightText: 2026 Mohamed Hammad <Mohamed.Hammad@SpacecraftSoftware.org>
# SPDX-License-Identifier: GPL-3.0-or-later
#
# Runs every check that CI runs. Usage: nix develop -c sh scripts/check.sh

set -eu

run() {
	printf '==> %s\n' "$*" >&2
	"$@"
}

run cargo fmt --all --check
run cargo clippy --locked --all-features --all-targets -- -D warnings
run cargo test --locked --all-features --all-targets
run cargo test --locked --all-features --doc
RUSTDOCFLAGS='-D warnings' run cargo doc --locked --no-deps --document-private-items
# Release builds take other code paths, so test them with overflow checks on
# (Steelbore Standard §3.2.2). Without LTO, which only costs time here.
CARGO_PROFILE_RELEASE_OVERFLOW_CHECKS=true CARGO_PROFILE_RELEASE_LTO=off \
	run cargo test --locked --release
run cargo audit
run cargo deny --locked check
run sh scripts/traceability.sh
run python3 scripts/guix-crates.py --check
run reuse lint --quiet
run nixfmt -sw 80 --check flake.nix packaging/default.nix
run make info
echo '[OK] every check passed' >&2
