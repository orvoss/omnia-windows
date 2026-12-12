//! Port of omnia-android's `mergeReviewGroups` (`OmniaMergeReview.kt`): "Find chats to merge", a review of chats on
//! different networks that look like the same person (the same name or phone number, [`merge_keys`]). Several chats
//! on one network (a bridge's duplicate rooms, two logins) are never offered: only the newest of them is.

use std::collections::{HashMap, HashSet};

use serde::Serialize;

use super::arrange::ChatRow;
use super::merge_suggestions::merge_keys;
use super::merged_chats::MergedChats;
use super::network::Network;

/// Chats that are probably one person: each on a network the others aren't on.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MergeGroup {
    /// Every room of the group, sorted and joined with commas: what "Not the same" remembers. A group that gains a chat
    /// has a new key, so it's offered again.
    pub key: String,
    pub chats: Vec<ReviewChat>,
}

/// A chat in a group: a single room, or a chat already merged (`room_ids`, main room first, shown as `room`).
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReviewChat {
    pub room: ChatRow,
    pub room_ids: Vec<String>,
    pub networks: Vec<Network>,
    pub latest_message: Option<i64>,
}

/// Groups of chats in `rooms` that share a name or phone number, each group one chat per network: of several chats
/// on one network only the one with the newest message is kept (the others are duplicates, not another way to reach
/// the person), and a chat already merged (`merged`) counts as one, with all its networks. Groups left with one
/// chat, `skipped` ones and anything `hidden` are left out. Newest first.
pub fn merge_review_groups(rooms: &[ChatRow], merged: &MergedChats, hidden: &HashSet<String>, skipped: &HashSet<String>) -> Vec<MergeGroup> {
    let mut seen_rooms = HashSet::new();
    let eligible: Vec<&ChatRow> =
        rooms.iter().filter(|r| !r.invited && r.folder.is_none()).filter(|r| seen_rooms.insert(r.room_id.as_str())).collect();
    let by_id: HashMap<&str, &ChatRow> = eligible.iter().map(|r| (r.room_id.as_str(), *r)).collect();

    let mut seen: HashSet<String> = HashSet::new();
    let mut units: Vec<ReviewChat> = Vec::new();
    let mut unit_keys: Vec<HashSet<String>> = Vec::new();
    for room in &eligible {
        if seen.contains(&room.room_id) {
            continue;
        }
        let ids = Some(merged.rooms_merged_with(&room.room_id)).filter(|ids| !ids.is_empty()).unwrap_or_else(|| vec![room.room_id.clone()]);
        seen.extend(ids.iter().cloned());
        if ids.iter().any(|id| hidden.contains(id)) {
            continue;
        }
        let members: Vec<&ChatRow> = ids.iter().filter_map(|id| by_id.get(id.as_str()).copied()).collect();
        let Some(first) = members.first() else { continue };
        let keys: HashSet<String> =
            members.iter().flat_map(|m| merge_keys(Some(&m.name), &m.heroes.iter().map(String::as_str).collect::<Vec<_>>())).collect();
        if keys.is_empty() {
            continue;
        }
        let mut networks: Vec<Network> = Vec::new();
        for network in members.iter().filter_map(|m| m.network) {
            if !networks.contains(&network) {
                networks.push(network);
            }
        }
        units.push(ReviewChat {
            room: (*first).clone(),
            room_ids: ids,
            networks,
            latest_message: members.iter().filter_map(|m| m.latest_message).max(),
        });
        unit_keys.push(keys);
    }

    // Chats sharing any key end up in one group (union-find).
    let mut parent: Vec<usize> = (0..units.len()).collect();
    fn find(parent: &mut [usize], i: usize) -> usize {
        let mut root = i;
        while parent[root] != root {
            root = parent[root];
        }
        parent[i] = root;
        root
    }
    let mut first_with_key: HashMap<&str, usize> = HashMap::new();
    for (index, keys) in unit_keys.iter().enumerate() {
        for key in keys {
            let other = *first_with_key.entry(key.as_str()).or_insert(index);
            if other != index {
                let (a, b) = (find(&mut parent, index), find(&mut parent, other));
                parent[a] = b;
            }
        }
    }
    let mut groups: Vec<(usize, Vec<usize>)> = Vec::new();
    for index in 0..units.len() {
        let root = find(&mut parent, index);
        match groups.iter_mut().find(|(r, _)| *r == root) {
            Some((_, members)) => members.push(index),
            None => groups.push((root, vec![index])),
        }
    }

    let newest = |c: &ReviewChat| c.latest_message.unwrap_or(i64::MIN);
    let mut result: Vec<MergeGroup> = groups
        .into_iter()
        .filter_map(|(_, members)| {
            // Merged chats first (they keep their main room), then newest; a chat adding no new network is a duplicate.
            let mut sorted: Vec<&ReviewChat> = members.iter().map(|&i| &units[i]).collect();
            sorted.sort_by(|a, b| (b.room_ids.len() > 1).cmp(&(a.room_ids.len() > 1)).then(newest(b).cmp(&newest(a))));
            let mut covered: HashSet<Option<Network>> = HashSet::new();
            let kept: Vec<ReviewChat> = sorted
                .into_iter()
                .filter(|chat| {
                    let networks: Vec<Option<Network>> =
                        if chat.networks.is_empty() { vec![None] } else { chat.networks.iter().copied().map(Some).collect() };
                    let adds_one = networks.iter().any(|n| !covered.contains(n));
                    covered.extend(networks);
                    adds_one
                })
                .cloned()
                .collect();
            (kept.len() >= 2).then(|| {
                let mut ids: Vec<&str> = kept.iter().flat_map(|c| c.room_ids.iter().map(String::as_str)).collect();
                ids.sort_unstable();
                MergeGroup { key: ids.join(","), chats: kept }
            })
        })
        .filter(|g| !skipped.contains(&g.key))
        .collect();
    let group_newest = |g: &MergeGroup| g.chats.iter().map(newest).max().unwrap_or(i64::MIN);
    result.sort_by_key(|a| std::cmp::Reverse(group_newest(a)));
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn room(id: &str, name: &str, network: Network, time: i64) -> ChatRow {
        ChatRow { id: id.into(), room_id: id.into(), name: name.into(), network: Some(network), latest_message: Some(time), ..ChatRow::default() }
    }

    fn none() -> HashSet<String> {
        HashSet::new()
    }

    fn ids(group: &MergeGroup) -> Vec<Vec<&str>> {
        group.chats.iter().map(|c| c.room_ids.iter().map(String::as_str).collect()).collect()
    }

    #[test]
    fn chats_on_one_network_are_duplicates_not_suggestions() {
        let rooms = [room("!a:s", "Taha", Network::GoogleMessages, 1), room("!b:s", "Taha", Network::GoogleMessages, 2)];
        assert!(merge_review_groups(&rooms, &MergedChats::default(), &none(), &none()).is_empty());
    }

    #[test]
    fn one_chat_per_network_is_offered_the_newest_of_duplicates() {
        let rooms = [
            room("!fb:s", "Jack Ryan", Network::Meta, 5),
            room("!old:s", "Jack Ryan", Network::GoogleMessages, 1),
            room("!new:s", "jack ryan", Network::GoogleMessages, 3),
            room("!x:s", "Someone else", Network::WhatsApp, 9),
        ];
        let groups = merge_review_groups(&rooms, &MergedChats::default(), &none(), &none());
        assert_eq!(groups.len(), 1);
        assert_eq!(ids(&groups[0]), [vec!["!fb:s"], vec!["!new:s"]]);
    }

    #[test]
    fn a_merged_chat_counts_as_one_with_all_its_networks() {
        let rooms = [
            room("!wa:s", "Alice", Network::WhatsApp, 1),
            room("!sig:s", "Alice", Network::Signal, 2),
            room("!sig2:s", "Alice", Network::Signal, 3),
            room("!tg:s", "Alice", Network::Telegram, 0),
        ];
        let merged = MergedChats { chats: vec![vec!["!wa:s".into(), "!sig:s".into()]] };
        let groups = merge_review_groups(&rooms, &merged, &none(), &none());
        // The merged chat first; the second Signal chat adds no network, so only Telegram joins it.
        assert_eq!(ids(&groups[0]), [vec!["!wa:s", "!sig:s"], vec!["!tg:s"]]);
    }

    #[test]
    fn skipped_groups_hidden_chats_and_finished_merges_are_left_out() {
        let rooms = [room("!a:s", "Bob", Network::WhatsApp, 1), room("!b:s", "Bob", Network::Signal, 2)];
        let key = merge_review_groups(&rooms, &MergedChats::default(), &none(), &none())[0].key.clone();
        assert_eq!(key, "!a:s,!b:s");
        assert!(merge_review_groups(&rooms, &MergedChats::default(), &none(), &HashSet::from([key])).is_empty());
        assert!(merge_review_groups(&rooms, &MergedChats::default(), &HashSet::from(["!a:s".to_owned()]), &none()).is_empty());
        let done = MergedChats { chats: vec![vec!["!a:s".into(), "!b:s".into()]] };
        assert!(merge_review_groups(&rooms, &done, &none(), &none()).is_empty());
    }

    #[test]
    fn a_shared_phone_number_groups_chats_with_different_names() {
        let mut wa = room("!wa:s", "Mum", Network::WhatsApp, 1);
        wa.heroes = vec!["@whatsapp_61400000000:example.com".into()];
        let sms = room("!sms:s", "+61 400 000 000", Network::GoogleMessages, 2);
        let groups = merge_review_groups(&[wa, sms], &MergedChats::default(), &none(), &none());
        assert_eq!(ids(&groups[0]), [vec!["!sms:s"], vec!["!wa:s"]]);
    }

    #[test]
    fn groups_are_newest_first_and_invites_and_folders_are_left_out() {
        let mut invite = room("!i:s", "Cy", Network::Telegram, 99);
        invite.invited = true;
        let rooms = [
            room("!a1:s", "Ann", Network::WhatsApp, 1),
            room("!a2:s", "Ann", Network::Signal, 2),
            room("!b1:s", "Ben", Network::WhatsApp, 10),
            room("!b2:s", "Ben", Network::Signal, 11),
            room("!c1:s", "Cy", Network::Signal, 3),
            invite,
        ];
        let groups = merge_review_groups(&rooms, &MergedChats::default(), &none(), &none());
        assert_eq!(groups.iter().map(|g| g.key.as_str()).collect::<Vec<_>>(), ["!b1:s,!b2:s", "!a1:s,!a2:s"]);
    }
}
