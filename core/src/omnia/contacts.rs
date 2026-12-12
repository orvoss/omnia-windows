//! Port of omnia-android's `OmniaContacts` (the pure part): the user's corrections to the People list, one entry per
//! person across networks.
//!
//! Stored in account data `contacts` as
//! `{"version": 1, "contacts": [{"id", "name", "rooms": [...]}], "apart": [["<room>", "<room>"], ...]}`. Clients guess
//! who is who from phone numbers and names ([`super::people`]); this holds what the user said instead.

use std::collections::{BTreeSet, HashSet};

use serde::Serialize;
use serde_json::{Value, json};

use super::account_data::{AccountDataType, is_room_id, object, overlay, text};

const VERSION: i64 = 1;

/// A person the user put together by hand: their chats (any of a merged chat's rooms) and the name they gave them.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Contact {
    pub id: String,
    pub name: Option<String>,
    pub rooms: Vec<String>,
}

/// The user's own word on who is who, which the People list's guesses (names, phone numbers) never override.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Contacts {
    pub contacts: Vec<Contact>,
    /// Chats the user said are different people, as pairs of rooms (sorted, so each pair is stored once).
    pub apart: BTreeSet<(String, String)>,
}

/// A pair of rooms in the order `apart` stores it.
pub fn apart_pair(a: &str, b: &str) -> (String, String) {
    if a <= b { (a.to_owned(), b.to_owned()) } else { (b.to_owned(), a.to_owned()) }
}

impl Contacts {
    /// The contact that has any of `room_ids`.
    pub fn contact_of<S: AsRef<str>>(&self, room_ids: &[S]) -> Option<&Contact> {
        self.contacts.iter().find(|c| c.rooms.iter().any(|r| room_ids.iter().any(|id| id.as_ref() == r)))
    }

    /// Names the person whose chats are `room_ids` (and keeps those chats together); a blank name goes back to the
    /// chat's.
    pub fn with_rename(&self, room_ids: &[String], name: Option<&str>) -> Contacts {
        let cleaned = name.map(str::trim).filter(|n| !n.is_empty()).map(str::to_owned);
        let mut out = self.clone();
        match self.contact_of(room_ids) {
            None => {
                let Some(name) = cleaned else { return out };
                out.contacts.push(Contact { id: new_id(), name: Some(name), rooms: distinct(room_ids.iter().cloned()) });
            }
            Some(existing) => {
                let rooms = distinct(existing.rooms.iter().chain(room_ids).cloned());
                if let Some(slot) = out.contacts.iter_mut().find(|c| c.id == existing.id && c.rooms == existing.rooms) {
                    *slot = Contact { id: existing.id.clone(), name: cleaned, rooms };
                }
            }
        }
        out
    }

    /// Puts the chats `room_ids` and `other_room_ids` together as one person (from "Add a chat").
    pub fn with_link(&self, room_ids: &[String], other_room_ids: &[String]) -> Contacts {
        let all: Vec<String> = room_ids.iter().chain(other_room_ids).cloned().collect();
        let (joined, rest): (Vec<&Contact>, Vec<&Contact>) = self.contacts.iter().partition(|c| c.rooms.iter().any(|r| all.contains(r)));
        let merged = Contact {
            id: joined.first().map(|c| c.id.clone()).unwrap_or_else(new_id),
            name: joined.iter().find_map(|c| c.name.clone()),
            rooms: distinct(joined.iter().flat_map(|c| c.rooms.iter().cloned()).chain(all)),
        };
        let rooms: HashSet<&String> = merged.rooms.iter().collect();
        let apart = self.apart.iter().filter(|(a, b)| !(rooms.contains(a) && rooms.contains(b))).cloned().collect();
        let mut contacts: Vec<Contact> = rest.into_iter().cloned().collect();
        contacts.push(merged);
        Contacts { contacts, apart }
    }

    /// "Not this person": the chat `chat_room_ids` is a different person from the chats `other_room_ids`.
    pub fn with_separated(&self, chat_room_ids: &[String], other_room_ids: &[String]) -> Contacts {
        let contacts = self
            .contacts
            .iter()
            .filter_map(|contact| {
                // Keep a name for the rest; a contact with no chats left (or one unnamed chat) means nothing.
                let rooms: Vec<String> = contact.rooms.iter().filter(|r| !chat_room_ids.contains(r)).cloned().collect();
                let keep = rooms.len() >= 2 || (!rooms.is_empty() && contact.name.is_some());
                keep.then(|| Contact { rooms, ..contact.clone() })
            })
            .collect();
        let mut apart = self.apart.clone();
        for a in chat_room_ids {
            for b in other_room_ids.iter().filter(|b| !chat_room_ids.contains(b)) {
                apart.insert(apart_pair(a, b));
            }
        }
        Contacts { contacts, apart }
    }
}

fn new_id() -> String {
    uuid::Uuid::new_v4().to_string()
}

fn distinct(rooms: impl IntoIterator<Item = String>) -> Vec<String> {
    let mut seen = HashSet::new();
    rooms.into_iter().filter(|r| seen.insert(r.clone())).collect()
}

fn rooms_of(value: Option<&Value>) -> Vec<String> {
    value
        .and_then(Value::as_array)
        .map(|list| list.iter().filter_map(Value::as_str).filter(|r| is_room_id(r)).map(str::to_owned).collect())
        .unwrap_or_default()
}

impl AccountDataType for Contacts {
    const EVENT_SUFFIX: &'static str = "contacts";

    fn parse(content: &Value) -> Self {
        let mut seen = HashSet::new();
        let contacts = content
            .get("contacts")
            .and_then(Value::as_array)
            .map(|list| {
                list.iter()
                    .filter_map(|entry| {
                        let fields = entry.as_object()?;
                        let id = text(fields.get("id"))?;
                        // A room belongs to one contact: a later copy is dropped.
                        let rooms: Vec<String> = rooms_of(fields.get("rooms")).into_iter().filter(|r| seen.insert(r.clone())).collect();
                        let name = text(fields.get("name")).map(|n| n.trim().to_owned()).filter(|n| !n.is_empty());
                        (!rooms.is_empty()).then_some(Contact { id, name, rooms })
                    })
                    .collect()
            })
            .unwrap_or_default();
        let apart = content
            .get("apart")
            .and_then(Value::as_array)
            .map(|list| {
                list.iter()
                    .filter_map(|pair| {
                        let rooms = rooms_of(Some(pair));
                        (pair.as_array().is_some_and(|p| p.len() == 2) && rooms.len() == 2 && rooms[0] != rooms[1])
                            .then(|| apart_pair(&rooms[0], &rooms[1]))
                    })
                    .collect()
            })
            .unwrap_or_default();
        Contacts { contacts, apart }
    }

    fn write(&self, previous: &Value) -> Value {
        // Unknown keys of a contact are kept from the previous contact with the same id.
        let before: Vec<&Value> = previous.get("contacts").and_then(Value::as_array).map(|l| l.iter().collect()).unwrap_or_default();
        let contacts: Vec<Value> = self
            .contacts
            .iter()
            .map(|contact| {
                let old = before.iter().find(|v| text(v.get("id")).as_deref() == Some(contact.id.as_str())).copied();
                let base = old.map(object).unwrap_or_default();
                overlay(
                    base,
                    [
                        ("id", Some(json!(contact.id))),
                        ("name", contact.name.as_ref().map(|n| json!(n))),
                        ("rooms", Some(json!(contact.rooms))),
                    ],
                )
            })
            .collect();
        let apart: Vec<Value> = self.apart.iter().map(|(a, b)| json!([a, b])).collect();
        overlay(
            object(previous),
            [("version", Some(json!(VERSION))), ("contacts", Some(Value::Array(contacts))), ("apart", Some(Value::Array(apart)))],
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(text: &str) -> String {
        text.to_owned()
    }
    const WA: &str = "!wa:s";
    const TG: &str = "!tg:s";
    const SIG: &str = "!sig:s";
    const BOB: &str = "!bob:s";

    fn contact(id: &str, name: Option<&str>, rooms: &[&str]) -> Contact {
        Contact { id: s(id), name: name.map(s), rooms: rooms.iter().map(|r| s(r)).collect() }
    }

    #[test]
    fn the_stored_format_reads_back() {
        let book = Contacts { contacts: vec![contact("c1", Some("Mum"), &[WA, TG])], apart: BTreeSet::from([apart_pair(SIG, WA)]) };
        assert_eq!(Contacts::parse(&book.write(&Value::Null)), book);
        assert_eq!(Contacts::parse(&json!("not json")), Contacts::default());
        // A room is in one contact only; a pair needs two different rooms.
        let odd = json!({
            "contacts": [{"id": "a", "rooms": ["!wa:s"]}, {"id": "b", "rooms": ["!wa:s", "!tg:s"]}, {"rooms": ["!sig:s"]}],
            "apart": [["!a:s", "!a:s"], ["!b:s"]],
        });
        assert_eq!(Contacts::parse(&odd), Contacts { contacts: vec![contact("a", None, &[WA]), contact("b", None, &[TG])], ..Default::default() });
    }

    #[test]
    fn writing_keeps_unknown_keys_and_the_version() {
        let previous = json!({
            "version": 1,
            "future": [1],
            "contacts": [{"id": "c1", "name": "Mum", "rooms": ["!wa:s"], "birthday": "1 May"}],
            "apart": [],
        });
        let mut book = Contacts::parse(&previous);
        book.contacts[0].name = Some(s("Mother"));
        let written = book.write(&previous);
        assert_eq!(written["future"], json!([1]));
        assert_eq!(written["version"], json!(1));
        assert_eq!(written["contacts"][0], json!({"id": "c1", "name": "Mother", "rooms": ["!wa:s"], "birthday": "1 May"}));
        // A contact without a name has no name key.
        book.contacts[0].name = None;
        assert!(book.write(&previous)["contacts"][0].get("name").is_none());
    }

    #[test]
    fn renaming_keeps_the_persons_chats_together_and_a_blank_name_keeps_them_but_drops_the_name() {
        let named = Contacts::default().with_rename(&[s(WA), s(TG)], Some(" Mum "));
        assert_eq!(named.contacts.len(), 1);
        assert_eq!(named.contacts[0].name.as_deref(), Some("Mum"));
        assert_eq!(named.contacts[0].rooms, [WA, TG]);
        let cleared = named.with_rename(&[s(WA), s(TG)], Some(""));
        assert_eq!(cleared.contacts[0].name, None);
        assert_eq!(cleared.contacts[0].rooms, [WA, TG]);
        // Nothing to store for an unnamed person who isn't a contact yet.
        assert_eq!(Contacts::default().with_rename(&[s(WA)], Some(" ")), Contacts::default());
    }

    #[test]
    fn separating_the_last_other_chat_leaves_no_empty_contact() {
        let book = Contacts::default().with_link(&[s(WA)], &[s(TG)]).with_separated(&[s(TG)], &[s(WA)]);
        assert!(book.contacts.is_empty());
        assert_eq!(book.apart, BTreeSet::from([apart_pair(TG, WA)]));
    }

    #[test]
    fn linking_joins_contacts_and_undoes_apart_pairs() {
        let book = Contacts::default().with_link(&[s(WA)], &[s(BOB)]).with_separated(&[s(TG)], &[s(WA)]);
        let again = book.with_link(&[s(WA), s(BOB)], &[s(TG)]);
        assert!(again.apart.is_empty());
        assert_eq!(again.contacts.len(), 1);
        assert_eq!(again.contacts[0].rooms.len(), 3);
        // The first joined contact's id and the first name survive.
        let named = Contacts::default().with_rename(&[s(WA)], Some("Mum")).with_link(&[s(WA)], &[s(TG)]);
        assert_eq!(named.contacts[0].name.as_deref(), Some("Mum"));
    }
}
