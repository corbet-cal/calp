// SPDX-License-Identifier: LGPL-3.0-only WITH LGPL-3.0-linking-exception
// Copyright (C) 2026 Julian Corbet

//! calp: the calendar plan. It owns the calendar-related Stalwart objects:
//! the `CalendarScheduling` singleton, the `services.caldav|carddav|webdav`
//! keys of `SystemSettings`, and the calendar permissions of roles. It reads a
//! declaration (`calendar.json`), extracts the same objects from a
//! `stalwart-cli snapshot` and reports drift. The plan model, the snapshot
//! reader and the diff are cmlp's; calp only selects and shapes.

use cmlp::{config::Config, diff, normalize, plan::{Entry, Plan}, render};
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, HashMap};

/// Keys of `SystemSettings.services` that calp owns.
pub const OWNED_SERVICES: &[&str] = &["caldav", "carddav", "webdav"];

/// Role permission names calp owns: these prefixes. `davFile*`, `davPrincipal*`,
/// `davExpandProperty` and `davSyncCollection` are shared dav machinery and
/// `davCard*` belongs to contacts; none of them is calp's.
pub const PERMISSION_PREFIXES: &[&str] = &[
    "calendar",
    "davCal",
    "jmapCalendar",
    "sysCalendar",
    "taskCalendar",
];

pub fn is_calendar_permission(name: &str) -> bool {
    PERMISSION_PREFIXES.iter().any(|p| name.starts_with(p))
        // `davCal` must not swallow `davCard`: prefixes differ at the 4th letter.
        && !name.starts_with("davCard")
}

/// The cmlp allow-list used to read a snapshot: calp keeps the wider types,
/// then narrows them itself.
// Domain is listed only so a reference to it (SystemSettings.defaultDomainId on every real server) resolves by key;
// calp reads nothing of it.
const CMLP_CONFIG: &str = r#"
[collections.Domain]
match = ["name"]
[collections.Role]
match = ["description"]
[singletons.CalendarScheduling]
[singletons.SystemSettings]
"#;

fn perm_map(v: Option<&Value>) -> Map<String, Value> {
    let mut out = Map::new();
    if let Some(Value::Object(m)) = v {
        for (k, val) in m {
            if is_calendar_permission(k) {
                out.insert(k.clone(), val.clone());
            }
        }
    }
    out
}

fn role_body(enabled: Map<String, Value>, disabled: Map<String, Value>) -> Option<Value> {
    if enabled.is_empty() && disabled.is_empty() {
        return None;
    }
    Some(json!({"enabledPermissions": enabled, "disabledPermissions": disabled}))
}

fn services_of(v: Option<&Value>) -> Map<String, Value> {
    let mut out = Map::new();
    if let Some(Value::Object(m)) = v {
        for k in OWNED_SERVICES {
            if let Some(x) = m.get(*k) {
                out.insert((*k).to_string(), x.clone());
            }
        }
    }
    out
}

fn assemble(
    scheduling: Option<Value>,
    services: Map<String, Value>,
    roles: BTreeMap<String, Value>,
) -> Plan {
    let mut plan = Plan::new();
    if let Some(s) = scheduling {
        plan.insert("CalendarScheduling".into(), Entry::Singleton(s));
    }
    if !services.is_empty() {
        plan.insert(
            "SystemSettings".into(),
            Entry::Singleton(json!({"services": services})),
        );
    }
    if !roles.is_empty() {
        plan.insert(
            "Role".into(),
            Entry::Collection {
                match_on: vec!["description".into()],
                items: roles,
            },
        );
    }
    plan
}

fn names(v: &Value, what: &str) -> Result<Map<String, Value>, String> {
    let mut out = Map::new();
    for n in v.as_array().ok_or(format!("{what}: expected a list"))? {
        let n = n.as_str().ok_or(format!("{what}: names are strings"))?;
        if !is_calendar_permission(n) {
            return Err(format!("{what}: {n} is not a calendar permission"));
        }
        out.insert(n.to_string(), Value::Bool(true));
    }
    Ok(out)
}

/// Read the declaration file (`calendar.json`) into a plan.
pub fn from_declaration(text: &str) -> Result<Plan, String> {
    let v: Value = serde_json::from_str(text).map_err(|e| format!("declaration: {e}"))?;
    let obj = v.as_object().ok_or("declaration: expected an object")?;
    for k in obj.keys() {
        if !["scheduling", "services", "roles"].contains(&k.as_str()) {
            return Err(format!("declaration: unknown key {k}"));
        }
    }
    let services = match obj.get("services") {
        None => Map::new(),
        Some(s) => {
            let m = s.as_object().ok_or("services: expected an object")?;
            if let Some(k) = m.keys().find(|k| !OWNED_SERVICES.contains(&k.as_str())) {
                return Err(format!("services: {k} is not owned by calp"));
            }
            m.clone()
        }
    };
    let mut roles = BTreeMap::new();
    if let Some(r) = obj.get("roles") {
        for (desc, body) in r.as_object().ok_or("roles: expected an object")? {
            let b = body.as_object().ok_or(format!("role {desc}: expected an object"))?;
            if let Some(k) = b.keys().find(|k| *k != "enabled" && *k != "disabled") {
                return Err(format!("role {desc}: unknown key {k}"));
            }
            let en = b.get("enabled").map_or(Ok(Map::new()), |x| names(x, desc))?;
            let di = b.get("disabled").map_or(Ok(Map::new()), |x| names(x, desc))?;
            if let Some(body) = role_body(en, di) {
                roles.insert(desc.clone(), body_with_description(desc, body));
            }
        }
    }
    let scheduling = match obj.get("scheduling") {
        None => None,
        Some(v) if v.is_object() => Some(v.clone()),
        Some(_) => return Err("scheduling: expected an object".into()),
    };
    Ok(assemble(scheduling, services, roles))
}

fn body_with_description(desc: &str, mut body: Value) -> Value {
    body["description"] = Value::String(desc.to_string());
    body
}

/// The snapshot as cmlp normalizes it with calp's allow-list: the whole `CalendarScheduling` and `SystemSettings`
/// singletons and every `Role`, not yet narrowed to what calp owns. `apply` needs the foreign parts too, because a
/// map-valued property (`services`, `enabledPermissions`) is written whole.
fn server_plan(snapshot: &str) -> Result<Plan, String> {
    let cfg = Config::parse(CMLP_CONFIG)?;
    Ok(normalize::normalize(snapshot, &cfg)?.0)
}

/// Narrow a normalized snapshot to the calendar-owned objects.
fn owned_slice(plan: &Plan) -> Plan {
    let scheduling = match plan.get("CalendarScheduling") {
        Some(Entry::Singleton(v)) => Some(v.clone()),
        _ => None,
    };
    let services = match plan.get("SystemSettings") {
        Some(Entry::Singleton(v)) => services_of(v.get("services")),
        _ => Map::new(),
    };
    let mut roles = BTreeMap::new();
    if let Some(Entry::Collection { items, .. }) = plan.get("Role") {
        for (key, v) in items {
            let en = perm_map(v.get("enabledPermissions"));
            let di = perm_map(v.get("disabledPermissions"));
            if let Some(body) = role_body(en, di) {
                roles.insert(key.clone(), body_with_description(key, body));
            }
        }
    }
    assemble(scheduling, services, roles)
}

/// Extract the calendar-owned objects from a `stalwart-cli snapshot`.
pub fn from_snapshot(snapshot: &str) -> Result<Plan, String> {
    Ok(owned_slice(&server_plan(snapshot)?))
}

/// The declaration (`calendar.json` text) that matches a snapshot: what `from_declaration` reads back into the same calendar-owned objects.
/// This is how a declaration is first written from a live server.
pub fn export(snapshot: &str) -> Result<String, String> {
    let plan = from_snapshot(snapshot)?;
    let mut out = Map::new();
    if let Some(Entry::Singleton(s)) = plan.get("CalendarScheduling") {
        out.insert("scheduling".into(), s.clone());
    }
    if let Some(Entry::Singleton(s)) = plan.get("SystemSettings") {
        if let Some(services) = s.get("services") {
            out.insert("services".into(), services.clone());
        }
    }
    if let Some(Entry::Collection { items, .. }) = plan.get("Role") {
        let names = |v: &Value, k: &str| -> Vec<Value> {
            // a map's keys come out sorted: serde_json maps are ordered
            v.get(k).and_then(Value::as_object).map(|m| m.keys().cloned().map(Value::String).collect()).unwrap_or_default()
        };
        let roles: Map<String, Value> = items
            .iter()
            .map(|(desc, v)| (desc.clone(), json!({"enabled": names(v, "enabledPermissions"), "disabled": names(v, "disabledPermissions")})))
            .collect();
        out.insert("roles".into(), Value::Object(roles));
    }
    let mut text = serde_json::to_string_pretty(&Value::Object(out)).map_err(|e| e.to_string())?;
    text.push('\n');
    Ok(text)
}

/// What `apply` decided.
#[derive(Debug, PartialEq)]
pub struct Applied {
    /// The NDJSON for `stalwart-cli apply --stdin`, one object per line; empty when the server already holds the declaration.
    pub lines: Vec<String>,
    /// What differs between declaration and server, in cmlp's drift report format (`no drift` when nothing).
    pub report: String,
    /// Calendar-owned things that exist on the server and that the declaration does not mention. apply never removes them.
    pub left: Vec<String>,
}

/// The server's value of a permission map with the calendar names replaced by the declared ones: the map is written whole,
/// so the permissions that are not calp's must travel along unchanged.
fn merged_permissions(server: Option<&Value>, declared: &Map<String, Value>) -> Map<String, Value> {
    let mut out = Map::new();
    if let Some(Value::Object(m)) = server {
        for (k, v) in m {
            if !is_calendar_permission(k) {
                out.insert(k.clone(), v.clone());
            }
        }
    }
    out.extend(declared.iter().map(|(k, v)| (k.clone(), v.clone())));
    out
}

/// The smallest apply that brings the calendar-owned objects of the server to the declaration, as the NDJSON that
/// `stalwart-cli apply --stdin` reads (rendered by cmlp's `render`, so the lines have the shape of every other plan apply).
///
/// * `CalendarScheduling` (update): only the declared fields that differ.
/// * `SystemSettings` (update): the `services` property, whole: the server's own services (imap, jmap, ...) with
///   the declared `caldav`, `carddav`, `webdav` written over them.
/// * `Role` (upsert by description): the permission maps that differ, whole: the server's non-calendar permissions with the
///   declared calendar ones. A role the declaration names but the server lacks is an error: calp creates no roles.
///
/// It prunes nothing: calendar objects, services and fields that exist on the server but not in the declaration are listed in
/// `left`. Nothing is returned (an error) when anything is wrong, so no half plan is ever emitted.
pub fn apply(declaration: &str, snapshot: &str) -> Result<Applied, String> {
    let want = from_declaration(declaration)?;
    let server = server_plan(snapshot)?;
    let have = owned_slice(&server);
    let report = diff::report(&diff::diff(&want, &have));
    let mut change = Plan::new();
    let mut left = Vec::new();
    let mut problems = Vec::new();

    // CalendarScheduling
    let server_scheduling = match server.get("CalendarScheduling") {
        Some(Entry::Singleton(Value::Object(m))) => Some(m),
        _ => None,
    };
    match want.get("CalendarScheduling") {
        Some(Entry::Singleton(Value::Object(w))) => {
            let fields: Map<String, Value> = w
                .iter()
                .filter(|(k, v)| server_scheduling.and_then(|h| h.get(*k)) != Some(*v))
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect();
            if !fields.is_empty() {
                change.insert("CalendarScheduling".into(), Entry::Singleton(Value::Object(fields)));
            }
            for k in server_scheduling.into_iter().flat_map(|h| h.keys()).filter(|k| !w.contains_key(*k)) {
                left.push(format!("CalendarScheduling.{k}"));
            }
        }
        _ => {
            if server_scheduling.is_some() {
                left.push("CalendarScheduling".to_string());
            }
        }
    }

    // SystemSettings.services
    let want_services = match want.get("SystemSettings") {
        Some(Entry::Singleton(v)) => v.get("services").and_then(Value::as_object).cloned().unwrap_or_default(),
        _ => Map::new(),
    };
    let server_settings = match server.get("SystemSettings") {
        Some(Entry::Singleton(v)) => Some(v),
        _ => None,
    };
    let server_services = server_settings.and_then(|v| v.get("services")).and_then(Value::as_object);
    if !want_services.is_empty() {
        // The services property is written whole. A snapshot that lacks it, or that holds none of the server's own services
        // (imap, jmap, smtp, ...), is not a snapshot of a working server: writing the declared three over it would erase the rest.
        let foreign = server_services.is_some_and(|s| s.keys().any(|k| !OWNED_SERVICES.contains(&k.as_str())));
        if server_settings.is_none() {
            problems.push("the snapshot has no SystemSettings, so the services of the server are not known".to_string());
        } else if !foreign {
            problems.push(
                "the snapshot's SystemSettings has no services besides caldav, carddav and webdav (none at all, or only those): refusing to write the services property over it"
                    .to_string(),
            );
        } else if want_services.iter().any(|(k, v)| server_services.and_then(|s| s.get(k)) != Some(v)) {
            let mut all = server_services.cloned().unwrap_or_default();
            all.extend(want_services.iter().map(|(k, v)| (k.clone(), v.clone())));
            change.insert("SystemSettings".into(), Entry::Singleton(json!({ "services": all })));
        }
    }
    for k in OWNED_SERVICES {
        if server_services.is_some_and(|s| s.contains_key(*k)) && !want_services.contains_key(*k) {
            left.push(format!("services.{k}"));
        }
    }

    // Role permissions
    let server_roles = match server.get("Role") {
        Some(Entry::Collection { items, .. }) => items.clone(),
        _ => BTreeMap::new(),
    };
    let mut role_changes = BTreeMap::new();
    let mut declared_roles = Vec::new();
    if let Some(Entry::Collection { items, .. }) = want.get("Role") {
        for (desc, body) in items {
            declared_roles.push(desc.clone());
            let Some(on_server) = server_roles.get(desc) else {
                problems.push(format!("Role {desc} is not on the server (calp creates no roles)"));
                continue;
            };
            let mut out = Map::new();
            for field in ["enabledPermissions", "disabledPermissions"] {
                let declared = perm_map(body.get(field));
                if perm_map(on_server.get(field)) != declared {
                    out.insert(field.to_string(), Value::Object(merged_permissions(on_server.get(field), &declared)));
                }
            }
            if !out.is_empty() {
                out.insert("description".into(), Value::String(desc.clone()));
                role_changes.insert(desc.clone(), Value::Object(out));
            }
        }
    }
    if !role_changes.is_empty() {
        change.insert("Role".into(), Entry::Collection { match_on: vec!["description".into()], items: role_changes });
    }
    if let Some(Entry::Collection { items, .. }) = have.get("Role") {
        for desc in items.keys().filter(|d| !declared_roles.contains(d)) {
            left.push(format!("Role {desc}"));
        }
    }

    if !problems.is_empty() {
        return Err(problems.join("; "));
    }
    let rendered = render::render(&change, &render::Secrets { env: HashMap::new(), dir: None })?;
    Ok(Applied { lines: rendered.lines, report, left })
}

/// Drift report and exit code (0 = none, 1 = drift) of declaration vs snapshot.
pub fn drift(declaration: &str, snapshot: &str) -> Result<(String, u8), String> {
    let want = from_declaration(declaration)?;
    let mut have = from_snapshot(snapshot)?;
    let undeclared = drop_undeclared_scheduling(&want, &mut have);
    let d = diff::diff(&want, &have);
    let mut report = diff::report(&d);
    for field in undeclared {
        report.push_str(&format!("not declared, not compared: CalendarScheduling.{field}\n"));
    }
    Ok((report, u8::from(!d.is_empty())))
}

/// Takes the settings the declaration does not name out of the server's `CalendarScheduling` and returns their names. `apply` leaves
/// them alone, so they are not drift either: a server version that brings new settings must not turn every report red.
fn drop_undeclared_scheduling(want: &Plan, have: &mut Plan) -> Vec<String> {
    let Some(Entry::Singleton(Value::Object(declared))) = want.get("CalendarScheduling") else {
        return Vec::new();
    };
    let Some(Entry::Singleton(Value::Object(server))) = have.get_mut("CalendarScheduling") else {
        return Vec::new();
    };
    let undeclared: Vec<String> = server.keys().filter(|k| !declared.contains_key(*k)).cloned().collect();
    for k in &undeclared {
        server.remove(k);
    }
    undeclared
}

#[cfg(test)]
mod tests {
    use super::*;

    const DECL: &str = r#"{
      "scheduling": {"enable": true, "maxRecipients": 50},
      "services": {"caldav": {"cleartext": false, "hostname": null}},
      "roles": {"Members": {"enabled": ["calendarSchedulingSend", "davCalGet"]}}
    }"#;

    fn snap(max: u32, perms: &str) -> String {
        format!(
            "{{\"@type\":\"update\",\"object\":\"x:CalendarScheduling\",\"value\":{{\"enable\":true,\"maxRecipients\":{max}}}}}\n\
             {{\"@type\":\"update\",\"object\":\"x:SystemSettings\",\"value\":{{\"defaultHostname\":\"mx.example.org\",\"services\":{{\"caldav\":{{\"cleartext\":false,\"hostname\":null}},\"imap\":{{\"cleartext\":true,\"hostname\":null}}}}}}}}\n\
             {{\"@type\":\"upsert\",\"object\":\"x:Role\",\"matchOn\":[\"description\"],\"value\":{{\"role-a\":{{\"description\":\"Members\",\"enabledPermissions\":{{{perms}}},\"disabledPermissions\":{{}},\"roleIds\":{{}},\"memberTenantId\":null}}}}}}\n"
        )
    }

    #[test]
    fn permission_filter() {
        for ok in ["calendarAlarmsSend", "davCalPut", "jmapCalendarGet", "sysCalendarGet", "taskCalendarItipMessage"] {
            assert!(is_calendar_permission(ok), "{ok}");
        }
        for no in ["davCardGet", "davFilePut", "davPrincipalList", "emailSend", "jmapMailboxGet"] {
            assert!(!is_calendar_permission(no), "{no}");
        }
    }

    #[test]
    fn no_drift_ignores_foreign_keys() {
        let s = snap(50, "\"calendarSchedulingSend\":true,\"davCalGet\":true,\"emailSend\":true");
        let (report, code) = drift(DECL, &s).unwrap();
        assert_eq!((code, report.as_str()), (0, "no drift\n"));
    }

    #[test]
    fn a_setting_the_declaration_does_not_name_is_listed_but_is_no_drift() {
        let s = snap(50, "\"calendarSchedulingSend\":true,\"davCalGet\":true").replace("\"maxRecipients\":50", "\"maxRecipients\":50,\"newInALaterServer\":7");
        let (report, code) = drift(DECL, &s).unwrap();
        assert_eq!(code, 0, "{report}");
        assert!(report.contains("not declared, not compared: CalendarScheduling.newInALaterServer"), "{report}");
        assert!(report.contains("no drift"), "{report}");
    }

    #[test]
    fn a_settings_reference_to_a_domain_is_no_error() {
        // A real server's SystemSettings names its default domain by id; the snapshot then holds that Domain too.
        let s = snap(50, "\"calendarSchedulingSend\":true,\"davCalGet\":true")
            .replace("\"defaultHostname\":\"mx.example.org\"", "\"defaultHostname\":\"mx.example.org\",\"defaultDomainId\":\"#domain-2\"")
            + "{\"@type\":\"upsert\",\"object\":\"x:Domain\",\"matchOn\":[\"name\"],\"value\":{\"domain-2\":{\"name\":\"example.org\"}}}\n";
        let (report, code) = drift(DECL, &s).unwrap();
        assert_eq!((code, report.as_str()), (0, "no drift\n"));
    }

    #[test]
    fn changed_scheduling_and_permission_drift() {
        let s = snap(100, "\"calendarSchedulingSend\":true,\"davCalGet\":true,\"davCalPut\":true");
        let (report, code) = drift(DECL, &s).unwrap();
        assert_eq!(code, 1);
        assert!(report.contains("maxRecipients: plan=50 server=100"), "{report}");
        assert!(report.contains("davCalPut: plan=(absent) server=true"), "{report}");
    }

    #[test]
    fn role_only_on_server() {
        let s = snap(50, "\"calendarSchedulingSend\":true,\"davCalGet\":true");
        let d = r#"{"scheduling": {"enable": true, "maxRecipients": 50}, "services": {"caldav": {"cleartext": false, "hostname": null}}}"#;
        let (report, code) = drift(d, &s).unwrap();
        assert_eq!(code, 1);
        assert!(report.contains("only on server: Role Members"), "{report}");
    }

    #[test]
    fn rejects_foreign_names_in_declaration() {
        assert!(from_declaration(r#"{"roles":{"A":{"enabled":["emailSend"]}}}"#).is_err());
        assert!(from_declaration(r#"{"services":{"imap":{}}}"#).is_err());
        assert!(from_declaration(r#"{"other":1}"#).is_err());
    }

    #[test]
    fn example_declaration_parses() {
        let p = from_declaration(include_str!("../examples/calendar.json")).unwrap();
        assert!(p.contains_key("CalendarScheduling") && p.contains_key("Role"));
    }
}
