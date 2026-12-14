use rusqlite::Connection;

use super::*;
use crate::db;
use crate::models::{EMPTY_DELTA, STATUS_STALE, STATUS_UNAVAILABLE};

#[test]
fn page_and_ai_views_agree_on_status_and_coverage() {
    let mut conn = Connection::open_in_memory().unwrap();
    db::migrate(&conn).unwrap();
    let now = db::now();
    conn.execute(
        "INSERT INTO stories (id, title, trashed, created_at, updated_at) VALUES (1, 'Story', 0, ?1, ?1)",
        [&now],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO scenes (id, story_id, summary, position, body_delta, notes_delta, version, trashed, created_at, updated_at)
         VALUES (1, 1, '', 1, ?1, ?2, 1, 0, ?3, ?3)",
        rusqlite::params![
            r#"{"ops":[{"insert":"Alice is a blacksmith.\n"}]}"#,
            EMPTY_DELTA,
            now
        ],
    )
    .unwrap();
    let character_id = create_character(&conn, 1, "Alice").unwrap();
    add_character_claim(
        &mut conn,
        1,
        &NewClaim {
            character_id,
            field: "role",
            text: "blacksmith",
            kind: "",
            position: None,
            sources: &[SourceInput {
                scene_id: 1,
                quote: "Alice is a blacksmith".into(),
                occurrence: None,
            }],
        },
    )
    .unwrap();
    conn.execute(
        "UPDATE scenes SET version=2, body_delta=?1 WHERE id=1",
        [r#"{"ops":[{"insert":"Alice is a blacksmith. She forges swords.\n"}]}"#],
    )
    .unwrap();

    let (page, _) = characters_page_view(&conn, 1).unwrap();
    let page_character = &page[0];
    let record = load_character_record(&conn, 1, character_id).unwrap();
    let mut resolver = crate::status::StatusResolver::new(&conn, 1);
    let ai_character = character_json(&evaluate_character(&mut resolver, &record));
    assert_eq!(page_character.worst_status, STATUS_STALE);
    assert_eq!(ai_character["worst_status"], STATUS_STALE);
    assert_eq!(page_character.stale_count, 1);
    assert_eq!(ai_character["stale_count"], 1);
    assert_eq!(page_character.fields[0].field, "role");
    assert_eq!(ai_character["field_coverage"], serde_json::json!(["role"]));

    conn.execute("UPDATE scenes SET trashed=1 WHERE id=1", [])
        .unwrap();
    let (page, _) = characters_page_view(&conn, 1).unwrap();
    let source = &page[0].fields[0].claims[0].sources[0];
    assert_eq!(source.status, STATUS_UNAVAILABLE);
    assert!(source.unavailable);
    assert_eq!(source.scene_label, "Source removed");

    let record = load_character_record(&conn, 1, character_id).unwrap();
    let mut resolver = crate::status::StatusResolver::new(&conn, 1);
    let evaluation = evaluate_character(&mut resolver, &record);
    assert_eq!(evaluation.worst_status, STATUS_UNAVAILABLE);
    let claim = claim_json(&evaluation.claims[0]);
    let encoded = claim.to_string();
    assert!(!encoded.contains("Alice is a blacksmith"));
    assert!(!encoded.contains("scene_id"));
}
