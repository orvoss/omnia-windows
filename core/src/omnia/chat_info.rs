//! Port of omnia-android's `OmniaChatInfo`: what the chat details pane works out about a bridged chat that doesn't need
//! the Matrix SDK: who a DM is with on the network (a WhatsApp phone number), the people count without the bridge
//! bot, and where to open the chat in the network's own app (here: its website, as the desktop has no app to launch).
//!
//! The network of a room is [`Network::of_room`]; the header's subtitle (the networks and the number) is
//! `ui/src/lib/chatInfo.ts`.

use serde::Serialize;

use super::network::Network;
use super::telegram_extras::whatsapp_chat_link;

/// Where a bridged chat can be opened in its network's own app: `link` for the chat itself when the network has a
/// link to one (WhatsApp's `wa.me`, Messenger's `m.me`), else the network's own page.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenInApp {
    pub network: Network,
    pub link: String,
}

/// What identifies the person a bridged DM is with on `network`: a WhatsApp phone number (`+61400123456`, from the ghost
/// `@whatsapp_<number>`). The other bridges' ghosts are internal ids (Telegram's numeric id, Instagram's pk, Signal's
/// UUID...) that mean nothing to the user, so those give `None`. A bridged DM isn't always marked direct (the bridge
/// bot makes it 3 members), so a chat counts as one when it is, or has at most 3 joined members and one ghost.
pub fn identifier_of<S: AsRef<str>>(network: Option<Network>, is_direct: bool, joined_members: u64, heroes: &[S]) -> Option<String> {
    if network != Some(Network::WhatsApp) || !(is_direct || joined_members <= 3) {
        return None;
    }
    let mut ghosts: Vec<&str> = heroes
        .iter()
        .map(AsRef::as_ref)
        .filter(|u| Network::of_user(u) == Some(Network::WhatsApp) && !Network::is_bridge_bot(u))
        .collect();
    ghosts.sort_unstable();
    ghosts.dedup();
    let [ghost] = ghosts.as_slice() else { return None };
    let digits = ghost.strip_prefix("@whatsapp_")?.split(':').next()?;
    (!digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit())).then(|| format!("+{digits}"))
}

/// The room's joined member count (`joined` counts the bridge bot) without the bots among the joined members.
pub fn people_count(joined: u64, joined_bots: u64) -> u64 {
    joined.saturating_sub(joined_bots)
}

/// Messenger's `m.me` link for the person a Messenger DM is with (ghosts are `@facebook_<id>`, `@meta_<id>` in older
/// rooms), or `None` for a group or someone whose id isn't a number.
fn messenger_link<S: AsRef<str>>(is_direct: bool, heroes: &[S]) -> Option<String> {
    if !is_direct {
        return None;
    }
    let mut ids: Vec<&str> = heroes
        .iter()
        .map(AsRef::as_ref)
        .filter_map(|u| {
            let local = u.strip_prefix('@')?.split(':').next()?;
            ["facebook_", "meta_"].iter().find_map(|prefix| local.strip_prefix(prefix))
        })
        .filter(|id| !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit()))
        .collect();
    ids.sort_unstable();
    ids.dedup();
    match ids.as_slice() {
        [one] => Some(format!("https://m.me/{one}")),
        _ => None,
    }
}

/// How to open a chat of `network` in its app, or `None` for a network omnia can't open (the phone's list: WhatsApp,
/// Messenger, Instagram, Telegram). The phone starts the app; the desktop opens the chat's link, else the network's
/// own page in the browser.
pub fn open_in_app<S: AsRef<str>>(network: Network, is_direct: bool, heroes: &[S]) -> Option<OpenInApp> {
    let link = match network {
        Network::WhatsApp => whatsapp_chat_link(is_direct, heroes).unwrap_or_else(|| "https://web.whatsapp.com/".to_owned()),
        Network::Meta => messenger_link(is_direct, heroes).unwrap_or_else(|| "https://www.messenger.com/".to_owned()),
        Network::Instagram => "https://www.instagram.com/direct/inbox/".to_owned(),
        Network::Telegram => "https://web.telegram.org/".to_owned(),
        _ => return None,
    };
    Some(OpenInApp { network, link })
}

#[cfg(test)]
mod tests {
    use super::*;

    const WA_DM: [&str; 1] = ["@whatsapp_61400123456:example.com"];

    #[test]
    fn a_whatsapp_dm_is_identified_by_its_phone_number() {
        assert_eq!(identifier_of(Some(Network::WhatsApp), true, 2, &WA_DM), Some("+61400123456".to_owned()));
    }

    #[test]
    fn no_identifier_for_a_group_a_lid_or_another_network() {
        assert_eq!(identifier_of(Some(Network::WhatsApp), false, 10, &WA_DM), None);
        // Not marked direct, but only the bot, me and them.
        assert_eq!(identifier_of(Some(Network::WhatsApp), false, 3, &WA_DM), Some("+61400123456".to_owned()));
        assert_eq!(identifier_of(Some(Network::WhatsApp), true, 2, &["@whatsapp_lid-1234:example.com"]), None);
        assert_eq!(identifier_of(Some(Network::Telegram), true, 2, &WA_DM), None);
        assert_eq!(identifier_of(None, true, 2, &WA_DM), None);
        assert_eq!(identifier_of(Some(Network::WhatsApp), true, 3, &["@whatsapp_1:x", "@whatsapp_2:x"]), None);
    }

    #[test]
    fn the_bot_doesnt_stop_a_ghost_being_the_only_other_person() {
        let with_bot = ["@whatsappbot:example.com", "@whatsapp_61400123456:example.com"];
        assert_eq!(identifier_of(Some(Network::WhatsApp), true, 3, &with_bot), Some("+61400123456".to_owned()));
    }

    #[test]
    fn the_people_count_leaves_out_the_joined_bots() {
        assert_eq!(people_count(3, 1), 2);
        // Members not loaded yet: the room's own count.
        assert_eq!(people_count(3, 0), 3);
        assert_eq!(people_count(0, 1), 0);
    }

    #[test]
    fn knows_how_to_open_each_network() {
        assert_eq!(
            open_in_app(Network::WhatsApp, true, &WA_DM),
            Some(OpenInApp { network: Network::WhatsApp, link: "https://wa.me/61400123456".into() })
        );
        // A WhatsApp group has no link of its own.
        assert_eq!(open_in_app(Network::WhatsApp, false, &WA_DM).unwrap().link, "https://web.whatsapp.com/");
        let messenger = ["@facebook_100:example.com"];
        assert_eq!(open_in_app(Network::Meta, true, &messenger).unwrap().link, "https://m.me/100");
        assert_eq!(open_in_app(Network::Meta, false, &messenger).unwrap().link, "https://www.messenger.com/");
        assert_eq!(open_in_app(Network::Telegram, true, &["@telegram_1:x"]).unwrap().link, "https://web.telegram.org/");
        assert_eq!(open_in_app(Network::Instagram, true, &["@instagram_1:x"]).unwrap().link, "https://www.instagram.com/direct/inbox/");
        assert_eq!(open_in_app(Network::Signal, true, &["@signal_1:x"]), None);
    }
}
