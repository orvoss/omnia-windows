//! Port of omnia-android's `OmniaPeopleMatching` (`omniaPeopleGroups`) and `OmniaPeople` (`groupedIntoPeople`): the
//! People list, one entry per person across networks, a unified contact.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use serde::Serialize;

use super::arrange::ChatRow;
use super::contacts::Contacts;
use super::merge_suggestions::{merge_keys, phone_number_in};
use super::network::Network;

/// A person in the People list: their one-to-one chats across networks, one per network and number (a merged chat
/// counts once, with all its networks), newest first.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Person {
    pub chats: Vec<PersonChat>,
    /// The name the user gave them, if any (the entry's name is this, else their newest chat's).
    pub contact_name: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PersonChat {
    pub room_id: String,
    pub networks: Vec<Network>,
    pub name: String,
    /// All the chat's rooms: `room_id` and, for a merged chat, the others.
    pub room_ids: Vec<String>,
    pub phone: Option<String>,
    pub latest_message: Option<i64>,
}

/// A one-to-one chat for [`people_groups`]: its rooms (a merged chat has several), name and members.
pub struct PersonCandidate {
    pub room_ids: Vec<String>,
    pub name: Option<String>,
    pub user_ids: Vec<String>,
}

/// Which chats are the same person, as groups of indexes into `candidates`, strongest evidence first:
///
/// 1. The user's own contacts ([`Contacts::contacts`]) always join their chats.
/// 2. A shared phone number joins chats.
/// 3. A shared name joins chats only when it's safe: never two people with different phone numbers, never a name that
///    several numbered people share (it's not known which one a chat without a number is), never into a different
///    contact.
///
/// Chats the user said are different people ([`Contacts::apart`]) are never joined by 2 or 3.
pub fn people_groups(candidates: &[PersonCandidate], book: &Contacts) -> Vec<Vec<usize>> {
    let n = candidates.len();
    let mut parent: Vec<usize> = (0..n).collect();
    fn find(parent: &mut [usize], i: usize) -> usize {
        let mut root = i;
        while parent[root] != root {
            root = parent[root];
        }
        let mut node = i;
        while parent[node] != root {
            let next = parent[node];
            parent[node] = root;
            node = next;
        }
        root
    }

    let keys: Vec<BTreeSet<String>> = candidates
        .iter()
        .map(|c| merge_keys(c.name.as_deref(), &c.user_ids.iter().map(String::as_str).collect::<Vec<_>>()))
        .collect();
    let phones: Vec<BTreeSet<String>> =
        keys.iter().map(|chat_keys| chat_keys.iter().filter(|k| k.starts_with("phone:")).cloned().collect()).collect();
    let contact_ids: Vec<Option<String>> = candidates.iter().map(|c| book.contact_of(&c.room_ids).map(|c| c.id.clone())).collect();
    // Per group (by its root): its phone numbers, contact and rooms.
    let mut group_phones: HashMap<usize, BTreeSet<String>> = HashMap::new();
    let mut group_contact: HashMap<usize, String> = HashMap::new();
    let mut group_rooms: HashMap<usize, HashSet<String>> = HashMap::new();
    for (i, candidate) in candidates.iter().enumerate() {
        group_phones.insert(i, phones[i].clone());
        if let Some(id) = &contact_ids[i] {
            group_contact.insert(i, id.clone());
        }
        group_rooms.insert(i, candidate.room_ids.iter().cloned().collect());
    }

    let join = |parent: &mut Vec<usize>,
                group_phones: &mut HashMap<usize, BTreeSet<String>>,
                group_contact: &mut HashMap<usize, String>,
                group_rooms: &mut HashMap<usize, HashSet<String>>,
                a: usize,
                b: usize| {
        let ra = find(parent, a);
        let rb = find(parent, b);
        if ra == rb {
            return;
        }
        parent[rb] = ra;
        let moved = group_phones.remove(&rb).unwrap_or_default();
        group_phones.entry(ra).or_default().extend(moved);
        let moved = group_rooms.remove(&rb).unwrap_or_default();
        group_rooms.entry(ra).or_default().extend(moved);
        if let Some(contact) = group_contact.remove(&rb) {
            group_contact.entry(ra).or_insert(contact);
        }
    };

    let kept_apart = |group_rooms: &HashMap<usize, HashSet<String>>, ra: usize, rb: usize| {
        let (rooms_a, rooms_b) = (&group_rooms[&ra], &group_rooms[&rb]);
        book.apart.iter().any(|(x, y)| (rooms_a.contains(x) && rooms_b.contains(y)) || (rooms_a.contains(y) && rooms_b.contains(x)))
    };
    let different_contacts = |group_contact: &HashMap<usize, String>, ra: usize, rb: usize| match (group_contact.get(&ra), group_contact.get(&rb)) {
        (Some(a), Some(b)) => a != b,
        _ => false,
    };

    // 1. The user's contacts.
    let mut by_contact: BTreeMap<&String, Vec<usize>> = BTreeMap::new();
    for (i, id) in contact_ids.iter().enumerate() {
        if let Some(id) = id {
            by_contact.entry(id).or_default().push(i);
        }
    }
    for members in by_contact.values() {
        for &other in &members[1..] {
            join(&mut parent, &mut group_phones, &mut group_contact, &mut group_rooms, members[0], other);
        }
    }

    // 2. Phone numbers.
    let mut by_phone: BTreeMap<&String, Vec<usize>> = BTreeMap::new();
    for (i, chat_phones) in phones.iter().enumerate() {
        for phone in chat_phones {
            by_phone.entry(phone).or_default().push(i);
        }
    }
    for members in by_phone.values() {
        for &other in &members[1..] {
            let ra = find(&mut parent, members[0]);
            let rb = find(&mut parent, other);
            if ra != rb && !kept_apart(&group_rooms, ra, rb) && !different_contacts(&group_contact, ra, rb) {
                join(&mut parent, &mut group_phones, &mut group_contact, &mut group_rooms, ra, rb);
            }
        }
    }

    // 3. Names, where they can only mean one person.
    let mut by_name: BTreeMap<&String, Vec<usize>> = BTreeMap::new();
    for (i, chat_keys) in keys.iter().enumerate() {
        for key in chat_keys.iter().filter(|k| k.starts_with("name:")) {
            by_name.entry(key).or_default().push(i);
        }
    }
    for members in by_name.values() {
        if members.len() < 2 {
            continue;
        }
        // Several people with this name and their own numbers: a chat without a number could be any of them.
        let numbered: BTreeSet<usize> =
            members.iter().map(|&m| find(&mut parent, m)).filter(|root| !group_phones[root].is_empty()).collect();
        if numbered.len() > 1 {
            continue;
        }
        for &other in &members[1..] {
            let ra = find(&mut parent, members[0]);
            let rb = find(&mut parent, other);
            if ra == rb || kept_apart(&group_rooms, ra, rb) || different_contacts(&group_contact, ra, rb) {
                continue;
            }
            let (phones_a, phones_b) = (&group_phones[&ra], &group_phones[&rb]);
            if !phones_a.is_empty() && !phones_b.is_empty() && phones_a.iter().all(|p| !phones_b.contains(p)) {
                continue;
            }
            join(&mut parent, &mut group_phones, &mut group_contact, &mut group_rooms, ra, rb);
        }
    }

    // The groups in the order their first chat comes in.
    let mut order: Vec<usize> = Vec::new();
    let mut groups: HashMap<usize, Vec<usize>> = HashMap::new();
    for i in 0..n {
        let root = find(&mut parent, i);
        groups.entry(root).or_insert_with(|| {
            order.push(root);
            Vec::new()
        });
        groups.get_mut(&root).expect("just inserted").push(i);
    }
    order.into_iter().map(|root| groups.remove(&root).expect("a group per root")).collect()
}

/// The People list: one-to-one chats grouped by person ([`people_groups`]: the user's contacts, then phone numbers,
/// then names where they're unambiguous), each shown as the person's newest chat with every network's badge. Of
/// several chats on one network with the same number (or none) only the newest is kept (a bridge's duplicate rooms),
/// unless the user put them in the contact. Newest first.
pub fn grouped_into_people(chats: Vec<ChatRow>, book: &Contacts) -> Vec<ChatRow> {
    let candidates: Vec<PersonCandidate> = chats
        .iter()
        .map(|c| PersonCandidate { room_ids: c.room_ids(), name: Some(c.name.clone()), user_ids: c.heroes.clone() })
        .collect();
    let mut people: Vec<ChatRow> = people_groups(&candidates, book)
        .into_iter()
        .map(|members| {
            let mut newest_first: Vec<&ChatRow> = members.iter().map(|&i| &chats[i]).collect();
            newest_first.sort_by_key(|c| std::cmp::Reverse(c.latest_message.unwrap_or(i64::MIN)));
            let all_rooms: Vec<String> = newest_first.iter().flat_map(|c| c.room_ids()).collect();
            let contact = book.contact_of(&all_rooms);
            let mut covered: HashSet<String> = HashSet::new();
            let kept: Vec<&ChatRow> = newest_first
                .into_iter()
                .filter(|chat| {
                    let hero_ids: Vec<&str> = chat.heroes.iter().map(String::as_str).collect();
                    let phone = merge_keys(Some(&chat.name), &hero_ids).into_iter().find(|k| k.starts_with("phone:")).unwrap_or_default();
                    // On networks without phone numbers (Telegram, Instagram, Messenger, Discord, Signal), distinct ghost
                    // IDs are different accounts with the same name: keep both so the user can separate them ("Not this
                    // person").
                    let account_id = if !phone.is_empty() {
                        phone
                    } else {
                        hero_ids
                            .iter()
                            .find(|id| {
                                is_user_id(id)
                                    && Network::of_user(id).is_some_and(|net| net != Network::GoogleMessages)
                                    && !Network::is_bridge_bot(id)
                            })
                            .map(|id| (*id).to_owned())
                            .unwrap_or_default()
                    };
                    let networks = networks_of(chat);
                    let slots: Vec<String> = if networks.is_empty() {
                        vec![format!("None|{account_id}")]
                    } else {
                        networks.iter().map(|n| format!("{n:?}|{account_id}")).collect()
                    };
                    let in_contact = contact.is_some_and(|c| chat.room_ids().iter().any(|id| c.rooms.contains(id)));
                    let fresh = slots.iter().any(|s| !covered.contains(s));
                    covered.extend(slots);
                    fresh || in_contact
                })
                .collect();
            let newest = kept[0];
            let person = Person {
                chats: kept
                    .iter()
                    .map(|chat| PersonChat {
                        room_id: chat.room_id.clone(),
                        networks: networks_of(chat),
                        name: chat.name.clone(),
                        room_ids: chat.room_ids(),
                        phone: phone_number_in(Some(&chat.name), &chat.heroes.iter().map(String::as_str).collect::<Vec<_>>()),
                        latest_message: chat.latest_message,
                    })
                    .collect(),
                contact_name: contact.and_then(|c| c.name.clone()),
            };
            let mut entry = newest.clone();
            if let Some(name) = contact.and_then(|c| c.name.clone()) {
                entry.name = name;
            }
            if kept.len() > 1 {
                entry.merged_networks = distinct(kept.iter().flat_map(|c| networks_of(c)));
            }
            // The person is unread if any of their chats is.
            entry.unread = kept.iter().map(|c| c.unread).sum();
            entry.notifications = kept.iter().map(|c| c.notifications).sum();
            entry.mentions = kept.iter().map(|c| c.mentions).sum();
            entry.marked_unread = kept.iter().any(|c| c.marked_unread);
            entry.person = Some(person);
            entry
        })
        .collect();
    people.sort_by_key(|c| std::cmp::Reverse(c.latest_message.unwrap_or(i64::MIN)));
    people
}

fn is_user_id(id: &str) -> bool {
    id.starts_with('@') && id.contains(':')
}

fn networks_of(chat: &ChatRow) -> Vec<Network> {
    distinct(chat.network.into_iter().chain(chat.merged_networks.iter().copied()))
}

fn distinct(networks: impl Iterator<Item = Network>) -> Vec<Network> {
    let mut out = Vec::new();
    for n in networks {
        if !out.contains(&n) {
            out.push(n);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::omnia::contacts::Contact;

    const WA: &str = "!wa:s";
    const TG: &str = "!tg:s";
    const SIG: &str = "!sig:s";
    const BOB: &str = "!bob:s";

    fn s(text: &str) -> String {
        text.to_owned()
    }

    fn chat(room: &str, name: Option<&str>, users: &[&str]) -> PersonCandidate {
        PersonCandidate { room_ids: vec![s(room)], name: name.map(s), user_ids: users.iter().map(|u| s(u)).collect() }
    }

    fn groups(book: &Contacts, chats: &[PersonCandidate]) -> BTreeSet<BTreeSet<String>> {
        people_groups(chats, book).into_iter().map(|g| g.into_iter().flat_map(|i| chats[i].room_ids.clone()).collect()).collect()
    }

    fn set(rooms: &[&str]) -> BTreeSet<String> {
        rooms.iter().map(|r| s(r)).collect()
    }

    // The phone's OmniaContactsTest.

    #[test]
    fn a_shared_phone_number_joins_chats_different_numbers_keep_the_same_name_apart() {
        let found = groups(
            &Contacts::default(),
            &[
                chat(WA, Some("Alice"), &["@whatsapp_61400000001:s"]),
                chat(SIG, Some("+61 400 000 001"), &[]),
                chat(TG, Some("Alice"), &["@telegram_99:s"]),
                chat(BOB, Some("Alice"), &["@whatsapp_61400000002:s"]),
            ],
        );
        // Two numbered Alices: the Telegram one could be either, so it stays on its own.
        assert_eq!(found, BTreeSet::from([set(&[WA, SIG]), set(&[TG]), set(&[BOB])]));
    }

    #[test]
    fn a_name_joins_chats_when_only_one_person_has_it() {
        let found = groups(
            &Contacts::default(),
            &[chat(WA, Some("Alice"), &["@whatsapp_61400000001:s"]), chat(TG, Some("alice"), &[]), chat(BOB, Some("Bob"), &[])],
        );
        assert_eq!(found, BTreeSet::from([set(&[WA, TG]), set(&[BOB])]));
    }

    #[test]
    fn the_users_contacts_and_apart_pairs_win_over_guesses() {
        let book = Contacts::default().with_link(&[s(WA)], &[s(BOB)]).with_separated(&[s(TG)], &[s(WA)]);
        let chats = [chat(WA, Some("Alice"), &[]), chat(TG, Some("Alice"), &[]), chat(BOB, Some("Bobby"), &[])];
        assert_eq!(groups(&book, &chats), BTreeSet::from([set(&[WA, BOB]), set(&[TG])]));
        // Adding the chat back undoes "not this person".
        let again = book.with_link(&[s(WA), s(BOB)], &[s(TG)]);
        assert!(again.apart.is_empty());
        assert_eq!(groups(&again, &chats), BTreeSet::from([set(&[WA, BOB, TG])]));
    }

    // The phone's OmniaPeopleTest.

    fn room(id: &str, name: &str, network: Option<Network>, time: i64, unread: u64) -> ChatRow {
        ChatRow {
            id: id.into(),
            room_id: id.into(),
            name: name.into(),
            network,
            latest_message: Some(time),
            notifications: unread,
            is_person: true,
            ..ChatRow::default()
        }
    }

    fn with_hero(mut row: ChatRow, hero: &str) -> ChatRow {
        row.heroes = vec![s(hero)];
        row
    }

    fn chat_ids(row: &ChatRow) -> Vec<&str> {
        row.person.as_ref().unwrap().chats.iter().map(|c| c.room_id.as_str()).collect()
    }

    #[test]
    fn one_entry_per_person_newest_chat_first_with_every_network() {
        let people = grouped_into_people(
            vec![
                room("!wa:s", "Alice", Some(Network::WhatsApp), 1, 2),
                room("!tg:s", "alice", Some(Network::Telegram), 5, 0),
                room("!tg-old:s", "Alice", Some(Network::Telegram), 0, 0),
                room("!bob:s", "Bob", Some(Network::Signal), 9, 0),
            ],
            &Contacts::default(),
        );
        assert_eq!(people.iter().map(|p| p.room_id.as_str()).collect::<Vec<_>>(), ["!bob:s", "!tg:s"]);
        let alice = &people[1];
        assert_eq!(alice.merged_networks, [Network::Telegram, Network::WhatsApp]);
        // The older Telegram chat is a duplicate, not another way to reach her.
        assert_eq!(chat_ids(alice), ["!tg:s", "!wa:s"]);
        assert_eq!(alice.notifications, 2);
        // Everyone has a contact card, even with one chat.
        assert_eq!(chat_ids(&people[0]), ["!bob:s"]);
    }

    #[test]
    fn the_contacts_name_is_shown_and_their_chats_stay_together_under_it() {
        let book = Contacts { contacts: vec![Contact { id: s("c"), name: Some(s("Mum")), rooms: vec![s("!wa:s"), s("!tg:s")] }], ..Default::default() };
        let people = grouped_into_people(
            vec![room("!wa:s", "Margaret", Some(Network::WhatsApp), 1, 0), room("!tg:s", "M", Some(Network::Telegram), 5, 0)],
            &book,
        );
        assert_eq!(people.len(), 1);
        assert_eq!(people[0].name, "Mum");
        assert_eq!(people[0].person.as_ref().unwrap().contact_name.as_deref(), Some("Mum"));
        assert_eq!(chat_ids(&people[0]), ["!tg:s", "!wa:s"]);
    }

    #[test]
    fn same_name_accounts_with_distinct_ghost_ids_on_non_phone_networks_are_both_kept() {
        let first = with_hero(room("!tg1:s", "Alex", Some(Network::Telegram), 5, 0), "@telegram_111:s");
        let second = with_hero(room("!tg2:s", "Alex", Some(Network::Telegram), 2, 0), "@telegram_222:s");
        let people = grouped_into_people(vec![first, second], &Contacts::default());
        assert_eq!(people.len(), 1);
        assert_eq!(chat_ids(&people[0]), ["!tg1:s", "!tg2:s"]);
    }

    #[test]
    fn a_persons_number_is_shown_on_their_chat() {
        let alice = with_hero(room("!wa:s", "Alice", Some(Network::WhatsApp), 1, 0), "@whatsapp_61400000001:s");
        let people = grouped_into_people(vec![alice], &Contacts::default());
        assert_eq!(people[0].person.as_ref().unwrap().chats[0].phone.as_deref(), Some("+61400000001"));
    }
}
