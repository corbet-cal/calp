// SPDX-License-Identifier: LGPL-3.0-only WITH LGPL-3.0-linking-exception
// Copyright (C) 2026 Julian Corbet

//! `calp apply` against a recorded (synthetic) snapshot: what it emits, that it keeps what is not calp's, and that the
//! result of the emitted lines, read back as a snapshot, shows no drift.

use serde_json::{json, Value};

const SNAPSHOT: &str = include_str!("fixtures/snapshot.ndjson");
const DECLARATION: &str = include_str!("fixtures/calendar.json");

fn lines(text: &str) -> Vec<Value> {
    text.lines().map(|l| serde_json::from_str(l).unwrap()).collect()
}

/// What `stalwart-cli apply` does with the rendered lines, as far as calp relies on it: an `update` sets the listed top-level
/// properties of a singleton, an `upsert` sets the listed properties of the object with the same match key. Read back as a snapshot.
fn simulate(snapshot: &str, applied: &[String]) -> String {
    let mut snap = lines(snapshot);
    for l in applied {
        let l: Value = serde_json::from_str(l).unwrap();
        let object = l["object"].as_str().unwrap();
        let target = |s: &Value| s["object"].as_str().unwrap().trim_start_matches("x:") == object;
        match l["@type"].as_str().unwrap() {
            "update" => {
                let s = snap.iter_mut().find(|s| target(s)).expect("singleton in the snapshot");
                for (k, v) in l["value"].as_object().unwrap() {
                    s["value"][k] = v.clone();
                }
            }
            "upsert" => {
                let key = l["matchOn"][0].as_str().unwrap();
                for item in l["value"].as_object().unwrap().values() {
                    let s = snap.iter_mut().find(|s| target(s)).expect("collection in the snapshot");
                    let hit = s["value"]
                        .as_object_mut()
                        .unwrap()
                        .values_mut()
                        .find(|o| o[key] == item[key])
                        .expect("object with this key");
                    for (k, v) in item.as_object().unwrap() {
                        hit[k] = v.clone();
                    }
                }
            }
            other => panic!("unexpected line type {other}"),
        }
    }
    snap.iter().map(|l| format!("{l}\n")).collect()
}

#[test]
fn applies_only_what_differs_and_keeps_what_is_not_calps() {
    let a = calp::apply(DECLARATION, SNAPSHOT).unwrap();
    let v: Vec<Value> = a.lines.iter().map(|l| serde_json::from_str(l).unwrap()).collect();
    // Roles (an upsert layer) come before the singletons, like every cmlp render.
    let kinds: Vec<_> = v.iter().map(|l| (l["@type"].as_str().unwrap(), l["object"].as_str().unwrap())).collect();
    assert_eq!(kinds, [("upsert", "Role"), ("update", "CalendarScheduling"), ("update", "SystemSettings")]);

    // Only the role whose calendar permissions differ, only the property that differs, the match key beside it.
    assert_eq!(v[0]["matchOn"], json!(["description"]));
    let roles = v[0]["value"].as_object().unwrap();
    assert_eq!(roles.len(), 1);
    let user = &roles["role-1"];
    assert_eq!(user["description"], "User");
    assert!(user.get("disabledPermissions").is_none() && user.get("roleIds").is_none());
    // the foreign permissions travel along, davCalPut (not declared) is gone, davCalQuery (declared) is there
    let en = user["enabledPermissions"].as_object().unwrap();
    for keep in ["emailSend", "jmapMailboxGet", "davCardGet", "davFilePut", "calendarSchedulingSend", "davCalGet", "jmapCalendarGet", "davCalQuery"] {
        assert_eq!(en.get(keep), Some(&json!(true)), "{keep}");
    }
    assert!(!en.contains_key("davCalPut"));

    // CalendarScheduling: the one field that differs.
    assert_eq!(v[1]["value"], json!({"maxRecipients": 50}));

    // SystemSettings: the services property only, with the server's own services kept and caldav changed.
    let settings = v[2]["value"].as_object().unwrap();
    assert_eq!(settings.keys().collect::<Vec<_>>(), ["services"]);
    let services = settings["services"].as_object().unwrap();
    assert_eq!(services.len(), 8);
    assert_eq!(services["caldav"], json!({"cleartext": true, "hostname": "cal.example.org"}));
    for own in ["imap", "jmap", "managesieve", "pop3", "smtp"] {
        assert_eq!(services[own], json!({"cleartext": false, "hostname": null}), "{own}");
    }
    assert!(a.left.is_empty(), "{:?}", a.left);
}

#[test]
fn the_applied_server_shows_no_drift_and_a_second_apply_is_empty() {
    let a = calp::apply(DECLARATION, SNAPSHOT).unwrap();
    let after = simulate(SNAPSHOT, &a.lines);
    let (report, code) = calp::drift(DECLARATION, &after).unwrap();
    assert_eq!((code, report.as_str()), (0, "no drift\n"));
    let again = calp::apply(DECLARATION, &after).unwrap();
    assert!(again.lines.is_empty(), "{:?}", again.lines);
    // and the parts that are not calp's are byte for byte what they were
    let foreign = |s: &str| {
        let roles = lines(s).into_iter().find(|l| l["object"] == "x:Role").unwrap();
        roles["value"]["role-a"]["enabledPermissions"]
            .as_object()
            .unwrap()
            .iter()
            .filter(|(k, _)| !calp::is_calendar_permission(k))
            .map(|(k, v)| format!("{k}={v}"))
            .collect::<Vec<_>>()
    };
    assert_eq!(foreign(SNAPSHOT), foreign(&after));
}

#[test]
fn an_exported_declaration_has_no_drift_against_its_snapshot() {
    let text = calp::export(SNAPSHOT).unwrap();
    let d: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(d["roles"]["User"]["enabled"], json!(["calendarSchedulingSend", "davCalGet", "davCalPut", "jmapCalendarGet"]));
    assert_eq!(d["services"].as_object().unwrap().len(), 8 - 5);
    assert_eq!(d["scheduling"]["maxRecipients"], 100);
    assert!(!text.contains("emailSend") && !text.contains("imap"));
    let (report, code) = calp::drift(&text, SNAPSHOT).unwrap();
    assert_eq!((code, report.as_str()), (0, "no drift\n"));
    assert!(calp::apply(&text, SNAPSHOT).unwrap().lines.is_empty());
}

#[test]
fn nothing_to_do_prints_nothing() {
    let first = calp::apply(DECLARATION, SNAPSHOT).unwrap();
    let after = simulate(SNAPSHOT, &first.lines);
    let a = calp::apply(DECLARATION, &after).unwrap();
    assert_eq!((a.lines.len(), a.report.as_str()), (0, "no drift\n"));
}

#[test]
fn permissions_move_between_enabled_and_disabled_per_declaration() {
    let d = r#"{"roles":{"Group":{"enabled":[],"disabled":["davCalGet"]}}}"#;
    let a = calp::apply(d, SNAPSHOT).unwrap();
    let v = lines(&a.lines.join("\n"));
    let group = &v[0]["value"]["role-1"];
    assert_eq!(group["enabledPermissions"], json!({"emailSend": true}));
    assert_eq!(group["disabledPermissions"], json!({"davCalGet": true}));
}

#[test]
fn what_the_declaration_does_not_mention_is_left_alone_and_named() {
    let d = r#"{"services":{"caldav":{"cleartext":false,"hostname":null}},"roles":{"User":{"enabled":["davCalGet"]}}}"#;
    let a = calp::apply(d, SNAPSHOT).unwrap();
    for named in ["CalendarScheduling", "services.carddav", "services.webdav", "Role Group", "Role System Administrator"] {
        assert!(a.left.iter().any(|l| l == named), "{named} in {:?}", a.left);
    }
    // nothing of it is written
    let all = a.lines.join("\n");
    assert!(!all.contains("CalendarScheduling") && !all.contains("\"carddav\":{\"cleartext\":true"));
    assert!(!all.contains("System Administrator"));
}

#[test]
fn a_declared_role_the_server_lacks_is_an_error_and_emits_nothing() {
    let d = r#"{"scheduling":{"maxRecipients":1},"roles":{"Nobody":{"enabled":["davCalGet"]}}}"#;
    let err = calp::apply(d, SNAPSHOT).unwrap_err();
    assert!(err.contains("Role Nobody is not on the server"), "{err}");
}

#[test]
fn services_without_the_servers_settings_are_refused() {
    let only_roles: String = SNAPSHOT.lines().filter(|l| !l.contains("SystemSettings")).map(|l| format!("{l}\n")).collect();
    let err = calp::apply(DECLARATION, &only_roles).unwrap_err();
    assert!(err.contains("no SystemSettings"), "{err}");
}

#[test]
fn a_snapshot_without_the_servers_own_services_is_refused() {
    // no `services` at all, and only the three that calp owns: either way the write would erase imap, jmap, smtp, ...
    let no_services = SNAPSHOT.replace(r#""services":{"caldav""#, r#""notservices":{"caldav""#);
    assert!(!no_services.contains(r#""services""#));
    let only_owned = {
        let mut v = lines(SNAPSHOT);
        let settings = v.iter_mut().find(|l| l["object"] == "x:SystemSettings").unwrap();
        for k in ["imap", "jmap", "managesieve", "pop3", "smtp"] {
            settings["value"]["services"].as_object_mut().unwrap().remove(k);
        }
        v.iter().map(|l| format!("{l}\n")).collect::<String>()
    };
    for (what, snap) in [("no services", no_services), ("only the owned services", only_owned)] {
        let err = calp::apply(DECLARATION, &snap).unwrap_err();
        assert!(err.contains("no services besides caldav, carddav and webdav"), "{what}: {err}");
    }
    // through the binary: exit 2 and nothing on stdout
    let dir = std::path::PathBuf::from(env!("CARGO_TARGET_TMPDIR"));
    let snap = dir.join("no-services.ndjson");
    std::fs::write(&snap, SNAPSHOT.replace(r#""services":{"caldav""#, r#""notservices":{"caldav""#)).unwrap();
    let decl = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/calendar.json");
    let o = std::process::Command::new(env!("CARGO_BIN_EXE_calp")).args(["apply", decl, snap.to_str().unwrap()]).output().unwrap();
    assert_eq!(o.status.code(), Some(2));
    assert!(o.stdout.is_empty());
    // a declaration without services does not need them
    let roles_only = r#"{"roles":{"Group":{"enabled":["davCalGet"]}}}"#;
    assert!(calp::apply(roles_only, &snap_text_without_services()).is_ok());
}

fn snap_text_without_services() -> String {
    SNAPSHOT.replace(r#""services":{"caldav""#, r#""notservices":{"caldav""#)
}

#[test]
fn bad_declarations_are_refused_before_anything_is_rendered() {
    for bad in [
        r#"{"roles":{"User":{"enabled":["emailSend"]}}}"#,
        r#"{"services":{"imap":{}}}"#,
        r#"{"scheduling":3}"#,
    ] {
        assert!(calp::apply(bad, SNAPSHOT).is_err(), "{bad}");
    }
}

mod cli {
    use std::process::{Command, Stdio};

    fn calp(args: &[&str]) -> std::process::Output {
        Command::new(env!("CARGO_BIN_EXE_calp"))
            .args(args)
            .stdin(Stdio::null())
            .output()
            .unwrap()
    }

    const DECL: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/calendar.json");
    const SNAP: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/snapshot.ndjson");

    #[test]
    fn apply_prints_the_lines_on_stdout_and_the_report_on_stderr() {
        let o = calp(&["apply", DECL, SNAP]);
        assert_eq!(o.status.code(), Some(0));
        assert_eq!(String::from_utf8(o.stdout).unwrap().lines().count(), 3);
        let err = String::from_utf8(o.stderr).unwrap();
        assert!(err.contains("maxRecipients: plan=50 server=100") && err.contains("calp apply: 3 line(s)"), "{err}");
    }

    #[test]
    fn export_prints_a_declaration() {
        let o = calp(&["export", SNAP]);
        assert_eq!(o.status.code(), Some(0));
        assert!(String::from_utf8(o.stdout).unwrap().contains("\"roles\""));
    }

    #[test]
    fn dry_run_prints_no_lines() {
        let o = calp(&["apply", "--dry-run", DECL, SNAP]);
        assert_eq!(o.status.code(), Some(0));
        assert!(o.stdout.is_empty());
        assert!(String::from_utf8(o.stderr).unwrap().contains("dry run"));
    }

    #[test]
    fn an_error_exits_2_with_nothing_on_stdout() {
        let o = calp(&["apply", DECL, "/nonexistent"]);
        assert_eq!(o.status.code(), Some(2));
        assert!(o.stdout.is_empty());
        assert_eq!(calp(&["apply", DECL]).status.code(), Some(2));
    }
}
