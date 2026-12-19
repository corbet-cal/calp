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
calp export snapshot.ndjson > calendar.json
```

`drift` exits 0 (no drift), 1 (drift, report on stdout) or 2 (error). `show` prints the calendar-owned objects of a snapshot in cmlp's plan file format; `export` prints them as a declaration (`calendar.json`), which is how a first declaration is written from a live server.

```
stalwart-cli snapshot ... | calp apply calendar.json - | stalwart-cli apply --stdin
calp apply --dry-run calendar.json snapshot.ndjson
```

## Apply

`apply` reads the declaration and a snapshot and prints the smallest set of lines (NDJSON, rendered by cmlp's `render`, the shape every plan apply has)
that brings the calendar-owned objects of the server to the declaration; it prints nothing when the server already matches. It never talks to the server.
What it needs the snapshot for: a map-valued property is written whole, so the part that is not calp's must travel along.

| Object | Operation | What is sent |
|---|---|---|
| `CalendarScheduling` | update | the declared fields that differ |
| `SystemSettings` | update | the `services` property only: the server's own services with the declared `caldav`, `carddav`, `webdav` written over them |
| `Role` | upsert by `description` | per role, the `enabledPermissions` / `disabledPermissions` map that differs: the server's non-calendar permissions plus the declared calendar ones |

Rules: it prunes nothing (calendar objects, services and fields that the server has and the declaration does not mention are listed on standard error as
"left alone"), it creates no role (a declared role the server lacks is an error), and on any error nothing is printed (exit 2). Report and summary go to
standard error, the lines to standard output; `--dry-run` prints no lines. A second run after a successful apply finds nothing to do.

## Job scripts

The release ships `calp-tools-v<version>.tar.gz` with two scripts under `bin/` (bash, `stalwart-cli` and `calp` on `PATH`; `STALWART_URL` and
`STALWART_RECOVERY_ADMIN` as `user:password`, read from the environment):

| Script | What it does |
|---|---|
| `calp-drift` | `stalwart-cli snapshot` of `CalendarScheduling SystemSettings Role Domain`, then `calp drift`; exit 0 / 1 / 2 as above. Read only. |
| `calp-apply` | the same snapshot, `calp apply`, and `stalwart-cli apply --stdin` for its lines; `CALP_APPLY_DRY_RUN=1` has the CLI only validate them. |

Paths (defaults for the job image): `CALP_DECLARATION` (`/plan/calendar.json`), `CALP_CA` (`/ca/ca.crt`), `CALP_SNAPSHOT`, `CALP_LINES`, `CALP_UNRESOLVED`
(the types the CLI may drop references to). Offline test: `tests/tools.sh`.

## Build

`cargo clippy -- -D warnings && cargo test`; the nix package is built by the deployer, nixcal. cmlp is a git dependency pinned by revision in `Cargo.toml`.

License: LGPL-3.0-or-later (COPYING, COPYING.LESSER).

## Releases

Each release on this forge (`https://git.corbet.ch/corbet-cal/calp/releases`) holds `calp-v<version>-x86_64-unknown-linux-musl`, the tool as one static
executable, `calp-tools-v<version>.tar.gz`, its job scripts, and `SHA256SUMS`. It is built only when a release is dispatched (`ccid release`), and packagers fetch it by version and checksum.
