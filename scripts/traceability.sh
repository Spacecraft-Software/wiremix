#!/bin/sh
# SPDX-FileCopyrightText: 2026 Mohamed Hammad <Mohamed.Hammad@SpacecraftSoftware.org>
# SPDX-License-Identifier: GPL-3.0-or-later
#
# Compares the requirements in AGENTS.md with the tests that cite them as
# "Verifies: WMX-SRS-nnn" (Steelbore Standard §21.3). Prints one line for each
# requirement. Fails if a requirement marked as verified by test has no test, or
# if a test cites a requirement that does not exist.

set -eu

markers=$(git grep -h -o -E 'Verifies: WMX-SRS-[0-9]{3}(, WMX-SRS-[0-9]{3})*' \
	-- src tests | grep -o -E 'WMX-SRS-[0-9]{3}' | sort)

MARKERS=$markers awk -F ' *[|] *' '
	BEGIN {
		n = split(ENVIRON["MARKERS"], list, "\n")
		for (i = 1; i <= n; i++) if (list[i] != "") tests[list[i]]++
	}
	$2 ~ /^WMX-SRS-[0-9]+$/ {
		known[$2] = 1
		total++
		printf "%s\t%s\t%s\t%d\n", $2, $7, $8, tests[$2]
		if ($8 == "verified") verified++
		if ($8 == "verified" && $7 == "T" && !tests[$2]) {
			print "[ERROR] " $2 " is verified, but no test cites it" > "/dev/stderr"
			bad = 1
		}
	}
	END {
		for (id in tests) if (!(id in known)) {
			print "[ERROR] a test cites unknown requirement " id > "/dev/stderr"
			bad = 1
		}
		if (!total) {
			print "[ERROR] no requirements found in AGENTS.md" > "/dev/stderr"
			bad = 1
		}
		printf "[INFO] %d of %d requirements verified\n", verified, total > "/dev/stderr"
		exit bad
	}
' AGENTS.md
