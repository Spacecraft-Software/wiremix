# Security Policy

## Reporting a problem

Email **<Mohamed.Hammad@SpacecraftSoftware.org>**. Never open a public issue for
a security problem. Include the output of `wiremix --version`, what you did, and
what happened.

This is a hobby project. You will get an answer within **14 days**.

## Scope

In scope: the `wiremix` and `wiremix-gui` programs, the patched dependency in
`vendor/`, and the files in `packaging/`. Of particular interest:

- names or properties set by another audio program that control the terminal,
  run something, or crash wiremix;
- a change to the audio setup that the user did not ask for, such as a write by
  a command that only reads or by `--dry-run`;
- anything that wiremix sends over the network. It should send nothing.

Out of scope: PipeWire itself, the session manager, and the
[upstream wiremix](https://github.com/tsowell/wiremix). Report those to their own
projects.

## Supported versions

Only the latest release of this fork gets fixes, as time allows. There are no
backports. Its releases start at 0.12.0; earlier versions are upstream's.

## Disclosure

Reports stay private for up to **90 days** after the first answer. We can agree on
a different time. After that the problem is published, fixed or not. A fix is
published as a GitHub security advisory that names the affected versions, the
fixed version, the impact and any workaround.

## Credit

Reporters are named in the advisory and in `CREDITS.md`, unless they prefer not
to be.
