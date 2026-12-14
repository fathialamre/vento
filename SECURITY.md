# Security policy

## Supported versions

Only the [latest release](https://github.com/fathialamre/vento/releases/latest)
gets security fixes. Vento updates itself on macOS and Windows, so a fix reaches
people through a new release.

## Reporting a vulnerability

Please do not open a public issue for a security problem.

Report it privately on GitHub instead: open the
[Security tab](https://github.com/fathialamre/vento/security) of this repository
and click **Report a vulnerability**. Only the maintainer sees the report.

Include what you can of:

- the version of Vento and the system (macOS, Windows or Linux, and its version);
- what an attacker can do, and what they need first (a file you open, a crafted
  archive, a network position);
- steps or a file that shows it.

Vento is maintained by one person, so replies can take a few days. You will hear
back within a week whether the report is confirmed, and once it is fixed, the
release notes credit you unless you ask not to be named.

## What counts

Problems like these are in scope:

- the updater installing anything other than the published release, or skipping
  the checksum check;
- an archive, image or PDF that makes Vento write outside the folder it was asked
  to use, or run code;
- files Vento creates losing the quarantine mark of their source on macOS, or the
  Mark of the Web on Windows;
- the GNOME Shell extension giving other apps access they would not have
  without it.

Bugs that need an attacker who already controls your user account, and crashes
with no further effect, are welcome as ordinary
[issues](https://github.com/fathialamre/vento/issues).
