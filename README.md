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

Rules: it refuses a snapshot whose `SystemSettings` has no `services`, or none besides caldav, carddav and webdav, when the declaration has services (the
property is written whole: such a snapshot is not of a working server and the write would erase imap, jmap, smtp and the rest; exit 2, nothing printed). It prunes nothing (calendar objects, services and fields that the server has and the declaration does not mention are listed on standard error as
"left alone"), it creates no role (a declared role the server lacks is an error), and on any error nothing is printed (exit 2). Report and summary go to
standard error, the lines to standard output; `--dry-run` prints no lines. A second run after a successful apply finds nothing to do.

### Limits worth knowing

- **Left alone is still drift, except for scheduling fields.** A service or a role that the server has and the declaration does not mention stays on the server and
  `calp drift` keeps reporting it, so the declaration has to name it (or the server be changed by hand) before the drift job goes quiet. A scheduling field the
  declaration does not mention is listed as left alone and is no drift: a new server version brings new fields with defaults of its own.
- **A role cannot be declared empty.** A role whose `enabled` and `disabled` lists are both empty is not part of the declaration (it reads as "not mentioned"), so the
  declaration cannot say "this role has no calendar permission" and apply never takes the last calendar permission away from a role that is not declared.
- **The foreign parts come from the normalized snapshot.** The permissions and services that travel along unchanged are read through cmlp's normalizer (sorted keys,
  server-set fields such as `createdAt` dropped at any depth). They are plain names and flags, so nothing is lost today; a new server-set field inside `services` or a
  permission map would be dropped on the next write.
- **Roles are the mail plan's.** calp changes the calendar permissions of a role that exists; it never creates, renames or deletes one.
- **The permission prefixes are code.** `calendar*`, `davCal*`, `jmapCalendar*`, `sysCalendar*` and `taskCalendar*` are `PERMISSION_PREFIXES` in `src/lib.rs`; the mail plan
  must leave out the same five (its `omit_prefix`), and a new calendar permission family needs both changed together.
- **Settings reload.** After a plan that touched `SystemSettings`, `calp-apply` runs the action ReloadSettings (`stalwart-cli create Action/ReloadSettings`), as the
  other settings appliers do; that command line is inferred from the CLI's `Object/Variant` naming and has not run against a server yet.

## Job scripts

The release ships `calp-tools-v<version>.tar.gz` with two scripts under `bin/` (bash, `stalwart-cli` and `calp` on `PATH`; `STALWART_URL` and
`STALWART_RECOVERY_ADMIN` as `user:password`, read from the environment):

| Script | What it does |
|---|---|
| `calp-drift` | `stalwart-cli snapshot` of `CalendarScheduling SystemSettings Role Domain`, then `calp drift`; exit 0 / 1 / 2 as above. Read only. |
| `calp-apply` | the same snapshot, `calp apply`, and `stalwart-cli apply --stdin` for its lines; `CALP_APPLY_DRY_RUN=1` has the CLI only validate them. |

Paths (defaults for the job image): `CALP_DECLARATION` (`/plan/calendar.json`), `CALP_CA` (`/ca/ca.crt`), `CALP_SNAPSHOT`, `CALP_LINES`, `CALP_UNRESOLVED`
(the types the CLI may drop references to; by default every type the server has
and the tool does not select). Offline test: `tests/tools.sh`.

## Build

`cargo clippy -- -D warnings && cargo test`; the nix package is built by the deployer, nixcal. cmlp is a git dependency pinned by revision in `Cargo.toml`.

License: `LGPL-3.0-only WITH LGPL-3.0-linking-exception`; see `LICENSE`.

## Releases

Each release on this forge (`https://git.corbet.ch/corbet-cal/calp/releases`) holds `calp-v<version>-x86_64-unknown-linux-musl`, the tool as one static
executable, `calp-tools-v<version>.tar.gz`, its job scripts, and `SHA256SUMS`. It is built only when a release is dispatched (`ccid release`), and packagers fetch it by version and checksum.
