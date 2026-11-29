//! A41: opt-in editing of ordinary entities, with a monotonically increasing
//! row revision. The UI never mutates primary keys or workflow state.
use super::{col, default, field_guards, param_type, table, Entity, Field, Ty};
use std::fmt::Write;

fn state(e: &Entity, f: &Field) -> String {
    format!("ed_{}_{}", e.name, f.name)
}
pub(super) fn states(e: &Entity, app: &mut String) {
    let n = &e.name;
    writeln!(app, "state eid_{n} = \"\"\nstate er_{n} = 0").unwrap();
    for f in &e.fields {
        writeln!(app, "state {} = {}", state(e, f), default(&f.ty)).unwrap();
    }
}
pub(super) fn services(e: &Entity, app: &mut String, api: &mut String, refresh: &str) {
    let n = &e.name;
    let t = table(e);
    // Bind the new values, successor, key and expected revision in SQL order.
    writeln!(api, "route POST \"/domain-{n}-edit\":").unwrap();
    for f in &e.fields {
        writeln!(api, "    param {}: {}", col(f), param_type(&f.ty)).unwrap();
    }
    api.push_str("    param next: int\n    param id: text\n    param expected: int\n    require id key\n    require expected range 0 2147483646\n    require next successor expected\n");
    field_guards(e, api);
    let assignments = e
        .fields
        .iter()
        .map(|f| format!("{}=?", col(f)))
        .collect::<Vec<_>>()
        .join(",");
    let mut using = e.fields.iter().map(col).collect::<Vec<_>>();
    using.extend(["next".into(), "id".into(), "expected".into()]);
    writeln!(api,"    transaction {}",serde_json::json!([{"sql":format!("UPDATE {t} SET {assignments},e_revision=? WHERE id=? AND e_revision=?"),"using":using}])).unwrap();
    writeln!(app,"service edit_{n}:\n    origin self\n    path \"/domain-{n}-edit\"\n    method POST\n    auth session\n    idempotency true\n    refresh {refresh}\n    body-field id eid_{n}\n    body-field expected er_{n}\n    body-field next er_{n} + 1").unwrap();
    for f in &e.fields {
        writeln!(app, "    body-field {} {}", col(f), state(e, f)).unwrap();
    }
    app.push_str("    response one:\n        kind text\n        affected int32\n        sequence int32\n        replayed bool\n");
}
pub(super) fn pick(e: &Entity, app: &mut String) {
    let n = &e.name;
    let bindings = e
        .fields
        .iter()
        .map(|f| format!("{}:{}", col(f), state(e, f)))
        .collect::<Vec<_>>()
        .join(" ");
    writeln!(app,"                            remote-pick \"Редактировать\" bindings \"id:eid_{n} e_revision:er_{n} {bindings}\"").unwrap();
}
pub(super) fn panel(e: &Entity, app: &mut String) {
    let n = &e.name;
    writeln!(app,"                        heading \"Редактирование\" level 3\n                        paragraph \"Выберите запись. После сохранения или конфликта обновите список и выберите запись заново.\"\n                        paragraph \"ID редактируемой записи:\"\n                        value eid_{n}\n                        paragraph \"Ожидаемая ревизия:\"\n                        value er_{n}").unwrap();
    for f in &e.fields {
        let widget = if matches!(f.ty, Ty::Bool) {
            "checkbox"
        } else {
            "input"
        };
        writeln!(
            app,
            "                        {widget} {} label \"{}\"",
            state(e, f),
            f.label
        )
        .unwrap();
    }
    writeln!(app,"                        request \"Сохранить изменения\" service edit_{n}\n                        remote edit_{n}:\n                            field affected\n                            field sequence\n                            field replayed").unwrap();
}
