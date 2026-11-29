//! A42: opt-in restricted deletion of versioned ordinary entities.
//! NativeLog tombstones prohibit reusing a removed primary key.
use super::{table, Entity};
use std::fmt::Write;

pub(super) fn states(e: &Entity, app: &mut String) {
    let n = &e.name;
    writeln!(
        app,
        "state did_{n} = \"\"\nstate dr_{n} = 0\nstate dc_{n} = false"
    )
    .unwrap();
}
pub(super) fn derive(e: &Entity, app: &mut String) {
    let n = &e.name;
    writeln!(
        app,
        "derive dselected_{n} = did_{n} != \"\"\nderive dconfirmed_{n} = dselected_{n} and dc_{n}"
    )
    .unwrap();
}
pub(super) fn actions(e: &Entity, app: &mut String) {
    let n = &e.name;
    writeln!(app,"action preparedelete_{n}:\n    dc_{n} = false\naction canceldelete_{n}:\n    dc_{n} = false").unwrap();
}
pub(super) fn services(e: &Entity, app: &mut String, api: &mut String, refresh: &str) {
    let n = &e.name;
    let t = table(e);
    writeln!(api,"route POST \"/domain-{n}-delete\":\n    param id: text\n    param expected: int\n    require id key\n    require expected range 0 2147483647\n    transaction {}",serde_json::json!([{"sql":format!("DELETE FROM {t} WHERE id=? AND e_revision=?"),"using":["id","expected"]}])).unwrap();
    writeln!(app,"service delete_{n}:\n    origin self\n    path \"/domain-{n}-delete\"\n    method POST\n    auth session\n    idempotency true\n    refresh {refresh}\n    delete-confirm dc_{n}\n    body-field id did_{n}\n    body-field expected dr_{n}\n    response one:\n        kind text\n        affected int32\n        sequence int32\n        replayed bool").unwrap();
}
pub(super) fn pick(e: &Entity, app: &mut String) {
    let n = &e.name;
    writeln!(app,"                            remote-pick \"Выбрать для удаления\" bindings \"id:did_{n} e_revision:dr_{n}\" action preparedelete_{n}").unwrap();
}
pub(super) fn panel(e: &Entity, app: &mut String) {
    let n = &e.name;
    writeln!(app,"                        when dselected_{n}:\n                            card:\n                                column gap 8:\n                                    heading \"Удаление записи\" level 3\n                                    paragraph \"Будет удалена только выбранная запись. Если на неё ссылаются другие записи, сервер откажет. ID нельзя использовать повторно.\"\n                                    paragraph \"ID:\"\n                                    value did_{n}\n                                    paragraph \"Ревизия:\"\n                                    value dr_{n}\n                                    checkbox dc_{n} label \"Подтверждаю удаление выбранной записи\"\n                                    when dconfirmed_{n}:\n                                        request \"Удалить окончательно\" service delete_{n}\n                                    button \"Снять подтверждение\" action canceldelete_{n} variant secondary\n                        remote delete_{n}:\n                            field affected\n                            field sequence\n                            field replayed").unwrap();
}
