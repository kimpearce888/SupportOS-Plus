use super::*;
use serde_json::json;

#[test]
fn thread_authors_of_type_system_user_are_attributed() {
    let thread = RealHelpScoutProvider::map_thread(
        &json!({
            "id": 88,
            "type": "message",
            "createdBy": {"type": "system_user", "id": 9},
        }),
        101,
    );
    assert_eq!(thread.created_by_system_user_id, Some(9));
}

#[test]
fn legacy_hyphenated_system_user_type_still_parses() {
    let thread = RealHelpScoutProvider::map_thread(
        &json!({
            "id": 88,
            "type": "message",
            "createdBy": {"type": "system-user", "id": 9},
        }),
        101,
    );
    assert_eq!(thread.created_by_system_user_id, Some(9));
}

#[test]
fn human_authors_are_not_system_users() {
    let thread = RealHelpScoutProvider::map_thread(
        &json!({
            "id": 88,
            "type": "message",
            "createdBy": {"type": "user", "id": 3},
        }),
        101,
    );
    assert_eq!(thread.created_by_system_user_id, None);
    assert_eq!(thread.created_by_user_id, Some(3));
}

#[test]
fn customer_authors_do_not_leak_into_system_user_attribution() {
    let thread = RealHelpScoutProvider::map_thread(
        &json!({
            "id": 88,
            "type": "message",
            "createdBy": {"type": "customer", "id": 12},
        }),
        101,
    );
    assert_eq!(thread.created_by_system_user_id, None);
    assert_eq!(thread.created_by_customer_id, Some(12));
}
