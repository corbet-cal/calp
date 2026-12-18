// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 Julian Corbet

//! calp: the calendar plan. It owns the calendar-related Stalwart objects:
//! the `CalendarScheduling` singleton, the `services.caldav|carddav|webdav`
//! keys of `SystemSettings`, and the calendar permissions of roles. It reads a
//! declaration (`calendar.json`), extracts the same objects from a
//! `stalwart-cli snapshot` and reports drift. The plan model, the snapshot
//! reader and the diff are cmlp's; calp only selects and shapes.

use cmlp::{config::Config, diff, normalize, plan::{Entry, Plan}};
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;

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
    Ok(assemble(obj.get("scheduling").cloned(), services, roles))
}

fn body_with_description(desc: &str, mut body: Value) -> Value {
    body["description"] = Value::String(desc.to_string());
    body
}

/// Extract the calendar-owned objects from a `stalwart-cli snapshot`.
pub fn from_snapshot(snapshot: &str) -> Result<Plan, String> {
    let cfg = Config::parse(CMLP_CONFIG)?;
    let (plan, _) = normalize::normalize(snapshot, &cfg)?;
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
    Ok(assemble(scheduling, services, roles))
}

/// Drift report and exit code (0 = none, 1 = drift) of declaration vs snapshot.
pub fn drift(declaration: &str, snapshot: &str) -> Result<(String, u8), String> {
    let want = from_declaration(declaration)?;
    let have = from_snapshot(snapshot)?;
    let d = diff::diff(&want, &have);
    Ok((diff::report(&d), u8::from(!d.is_empty())))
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
