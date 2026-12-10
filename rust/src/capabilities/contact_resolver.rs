//! The passive people index — v1 `capabilities/contact_resolver.py` (101 lines).
//!
//! Two storage formats coexist under `kind='contact'` (`contact_resolver.py:3-14`):
//! a lightweight IMAP-sender row `contact:<email>` → `<display name>` written by
//! `index_person` (`:31-47`), and a rich CardDAV profile `contact:<Display Name>`
//! → a JSON vCard written by `index_contact_profile` (`:50-66`). `resolve` (`:81-101`)
//! reads both back through `_parse_contact_row` (`:69-78`). Contacts keep their own
//! data-graph kind so a real contact is never crowded out of a shared top-N window
//! (`:10-14`).

use serde_json::{Map, Value};

/// v1 `_CONTACT_KEY_PREFIX` (`contact_resolver.py:28`).
pub const CONTACT_KEY_PREFIX: &str = "contact:";

/// v1 `models.contact.ContactRow` — the `kind='contact'` row the resolver reads
/// back (`contact_resolver.py:23,92-95`).
#[derive(Clone, Debug)]
pub struct ContactRow {
    pub key: String,
    pub value: String,
}

/// The store side: v1 `services.contact_service.ContactService().store(...)`
/// (`:41,60`) and the FTS5 `ContactRow.search` (`:92`). The data-graph write itself
/// belongs to the storage wave (pass 3/11), so it is a seam here; a row lookup is
/// ranked by FTS rank there, exactly as v1 leaves it to SQLite.
pub trait ContactIndex: Send + Sync {
    fn store(&self, key: &str, value: &str, source: &str) -> Result<(), String>;

    fn search(&self, query: &str, limit: usize) -> Vec<ContactRow>;
}

/// v1 `index_person` (`contact_resolver.py:31-47`): a person is only worth an
/// index row when there is a real email *and* a real display name.
pub fn index_person(index: &dyn ContactIndex, email: &str, name: Option<&str>, source: &str) {
    let display = name.unwrap_or("").trim();
    let email = email.trim();
    if email.is_empty() || !email.contains('@') || display.is_empty() {
        return;
    }
    let key = format!("{CONTACT_KEY_PREFIX}{}", email.to_lowercase());
    // v1 swallows a failed write at debug level (`:46-47`): a person we could not
    // index is not a failure the caller can act on.
    let _ = index.store(&key, display, source);
}

/// v1 `index_contact_profile` (`contact_resolver.py:50-66`): the vCard's `fn` is
/// the key, the whole profile is the value.
pub fn index_contact_profile(index: &dyn ContactIndex, profile: &Map<String, Value>, source: &str) {
    let name = profile
        .get("fn")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    if name.is_empty() {
        return;
    }
    let key = format!("{CONTACT_KEY_PREFIX}{name}");
    let _ = index.store(
        &key,
        &serde_json::to_string(profile).unwrap_or_default(),
        source,
    );
}

/// v1 `_parse_contact_row` (`contact_resolver.py:69-78`): a rich row parses to its
/// JSON profile; anything else is a lightweight row, whose key suffix is the email.
pub fn parse_contact_row(key: &str, raw_value: &str) -> Value {
    if let Ok(parsed @ Value::Object(_)) = serde_json::from_str::<Value>(raw_value) {
        return parsed;
    }
    let suffix = key.strip_prefix(CONTACT_KEY_PREFIX).unwrap_or(key);
    let mut row = Map::new();
    row.insert("email".to_string(), Value::String(suffix.to_string()));
    row.insert("name".to_string(), Value::String(raw_value.to_string()));
    Value::Object(row)
}

/// v1 `resolve` (`contact_resolver.py:81-101`): blank input means no rows, and a
/// failing search is an empty answer rather than an error.
pub fn resolve(index: &dyn ContactIndex, identifier: &str, limit: usize) -> Vec<Value> {
    let identifier = identifier.trim();
    if identifier.is_empty() {
        return Vec::new();
    }
    index
        .search(identifier, limit)
        .into_iter()
        .map(|row| parse_contact_row(&row.key, &row.value))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    #[derive(Default)]
    struct Memory {
        rows: Mutex<Vec<(String, String)>>,
    }

    impl ContactIndex for Memory {
        fn store(&self, key: &str, value: &str, _source: &str) -> Result<(), String> {
            self.rows
                .lock()
                .unwrap()
                .push((key.to_string(), value.to_string()));
            Ok(())
        }

        fn search(&self, query: &str, limit: usize) -> Vec<ContactRow> {
            self.rows
                .lock()
                .unwrap()
                .iter()
                .filter(|(key, value)| {
                    key.contains(&query.to_lowercase()) || value.to_lowercase().contains(query)
                })
                .take(limit)
                .map(|(key, value)| ContactRow {
                    key: key.clone(),
                    value: value.clone(),
                })
                .collect()
        }
    }

    #[test]
    fn a_person_without_an_email_or_a_name_is_not_indexed() {
        let store = Memory::default();
        index_person(&store, "", Some("Ann"), "imap");
        index_person(&store, "ann@example.com", None, "imap");
        index_person(&store, "annexample.com", Some("Ann"), "imap");
        assert!(store.rows.lock().unwrap().is_empty());
        index_person(&store, " Ann@Example.com ", Some(" Ann "), "imap");
        assert_eq!(store.rows.lock().unwrap().len(), 1);
        assert_eq!(store.rows.lock().unwrap()[0].0, "contact:ann@example.com");
        assert_eq!(store.rows.lock().unwrap()[0].1, "Ann");
    }

    #[test]
    fn a_profile_is_keyed_by_its_full_name() {
        let store = Memory::default();
        let mut profile = Map::new();
        profile.insert("fn".to_string(), Value::String("Ann Grech".to_string()));
        profile.insert(
            "email".to_string(),
            Value::String("ann@example.com".to_string()),
        );
        index_contact_profile(&store, &profile, "carddav");
        // The row is taken out of the store before it is parsed: two guards on the
        // same mutex in one expression would deadlock, std mutexes are not reentrant.
        let row = store.rows.lock().unwrap().first().expect("a row").clone();
        assert_eq!(row.0, "contact:Ann Grech");
        let parsed = parse_contact_row(&row.0, &row.1);
        assert_eq!(parsed["fn"], "Ann Grech");
    }

    #[test]
    fn a_lightweight_row_reads_back_as_email_and_name() {
        let parsed = parse_contact_row("contact:ann@example.com", "Ann");
        assert_eq!(parsed["email"], "ann@example.com");
        assert_eq!(parsed["name"], "Ann");
    }

    #[test]
    fn a_blank_identifier_never_reaches_the_store() {
        let store = Memory::default();
        store
            .rows
            .lock()
            .unwrap()
            .push(("contact:Ann".to_string(), "Ann".to_string()));
        assert!(resolve(&store, "   ", 5).is_empty());
        assert_eq!(resolve(&store, "ann", 5).len(), 1);
    }
}
