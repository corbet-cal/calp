# calp

<!-- ccid:security:begin (rendered by ccid render; do not edit by hand) -->
**Security and dependencies:** watched by Renovate (with OSV vulnerability alerts); an update is merged only when its tests pass. See the [security policy](SECURITY.md).
<!-- ccid:security:end -->

The calendar plan. calp owns the calendar-related objects of a Stalwart server and reports when the live server differs from the declaration.
It is the calendar sibling of cmlp (the mail plan) and reuses cmlp as a library: the plan model, the `stalwart-cli snapshot` reader and the diff are cmlp's.

## What calp owns

- the `CalendarScheduling` singleton (all of it),
- `SystemSettings.services.caldav`, `.carddav` and `.webdav` (the other keys of `SystemSettings` stay with the mail plan),
- the calendar permissions of roles, by name prefix: `calendar*`, `davCal*`, `jmapCalendar*`, `sysCalendar*`, `taskCalendar*`.
  Not owned: `davCard*` (contacts), `davFile*`, `davPrincipal*`, `davExpandProperty`, `davSyncCollection` (shared dav machinery), and every non-calendar permission.

## Declaration file (`calendar.json`)

```json
{
  "scheduling": { "...": "the CalendarScheduling value" },
  "services":   { "caldav": { "cleartext": false, "hostname": null } },
  "roles":      { "<role description>": { "enabled": ["davCalGet"], "disabled": [] } }
}
```

Every key is optional. Unknown keys, services other than the three above and non-calendar permission names are errors. See `examples/calendar.json`.

## Use

```
stalwart-cli snapshot ... | calp drift calendar.json -
calp show snapshot.ndjson
```

`drift` exits 0 (no drift), 1 (drift, report on stdout) or 2 (error). `show` prints the calendar-owned objects of a snapshot in cmlp's plan file format.
Applying (render) is not part of v0; a drift is resolved by editing the declaration or the server by hand.

## Build

`cargo test`; the nix package is built by the deployer, nixcal. cmlp is a git dependency pinned by revision in `Cargo.toml`.

License: LGPL-3.0-or-later (COPYING, COPYING.LESSER).

## Releases

Each release on this forge (`https://git.corbet.ch/corbet-cal/calp/releases`) holds `calp-v<version>-x86_64-unknown-linux-musl`, the tool as one static
executable, and `SHA256SUMS`. It is built only when a release is dispatched (`ccid release`), and packagers fetch it by version and checksum.
