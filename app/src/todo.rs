//! "Make task": hands a message to the To-Do desktop app's quick add (github.com/orvoss/todo-windows and todo-arch),
//! like the phone's share to To-Do. To-Do takes `--quick-add --text <text> --from <who> --link <matrix: link>`; a
//! running To-Do gets them through its single-instance plugin, so this works whether it's open or not.

use std::path::PathBuf;
use std::process::Command;

use omnia_core::omnia::display_names;
use omnia_core::omnia::network::Network;

/// "Ann on WhatsApp": who sent the message and where, or nothing for the user's own messages.
pub fn from_line(sender_name: Option<&str>, sender: &str) -> Option<String> {
    let name = sender_name.map(display_names::clean).filter(|n| !n.trim().is_empty());
    let network = Network::of_user(sender).map(|n| n.display_name().to_string());
    let parts: Vec<String> = name.into_iter().chain(network).collect();
    (!parts.is_empty()).then(|| parts.join(" on "))
}

/// A `matrix:` link to a message, which omnia opens at that message (the phone's `omniaMessageLink`).
pub fn message_link(room_id: &str, event_id: &str) -> String {
    format!("matrix:roomid/{}/e/{}", room_id.trim_start_matches('!'), event_id.trim_start_matches('$'))
}

/// Where To-Do is installed, if it is.
fn todo_program() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        // The NSIS installer's per-user folder (todo-windows' `installMode: currentUser`), else a per-machine one.
        // The program is named after the product or the cargo package, depending on the bundler's version.
        let dirs = [std::env::var_os("LOCALAPPDATA"), std::env::var_os("ProgramFiles")];
        dirs.into_iter()
            .flatten()
            .flat_map(|d| ["To-Do.exe", "todo.exe"].map(|exe| PathBuf::from(&d).join("To-Do").join(exe)))
            .find(|p| p.is_file())
    }
    #[cfg(target_os = "macos")]
    {
        let candidates = [
            Some(PathBuf::from("/Applications/To-Do.app/Contents/MacOS/To-Do")),
            dirs::home_dir().map(|h| h.join("Applications/To-Do.app/Contents/MacOS/To-Do")),
        ];
        if let Some(found) = candidates.into_iter().flatten().find(|p| p.is_file()) {
            return Some(found);
        }
        let path = std::env::var_os("PATH").unwrap_or_default();
        std::env::split_paths(&path).map(|d| d.join("todo-desktop")).find(|p| p.is_file())
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        // todo-arch's package puts `todo-desktop` on the PATH.
        let path = std::env::var_os("PATH").unwrap_or_default();
        std::env::split_paths(&path).map(|d| d.join("todo-desktop")).find(|p| p.is_file())
    }
}

/// Opens To-Do's quick add with the message. Errs with what to tell the user when To-Do isn't installed.
pub fn open_quick_add(text: &str, from: Option<&str>, link: Option<&str>) -> Result<(), String> {
    let program = todo_program().ok_or_else(|| "To-Do isn't installed on this computer".to_string())?;
    let mut command = Command::new(program);
    command.args(["--quick-add", "--text", text]);
    if let Some(from) = from {
        command.args(["--from", from]);
    }
    if let Some(link) = link {
        command.args(["--link", link]);
    }
    let mut child = command.spawn().map_err(|e| format!("Couldn't open To-Do: {e}"))?;
    // A running To-Do takes the arguments and this copy quits at once: reap it so it doesn't linger.
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn from_names_the_sender_and_network() {
        assert_eq!(
            from_line(Some("Ann (WA)"), "@whatsapp_61400111222:example.com").as_deref(),
            Some("Ann on WhatsApp")
        );
        assert_eq!(from_line(Some("Bob"), "@bob:matrix.org").as_deref(), Some("Bob"));
        assert_eq!(from_line(None, "@telegram_123:example.com").as_deref(), Some("Telegram"));
        assert_eq!(from_line(Some("  "), "@bob:matrix.org"), None);
    }

    #[test]
    fn link_is_the_phones_matrix_link() {
        assert_eq!(message_link("!abc:example.com", "$ev1"), "matrix:roomid/abc:example.com/e/ev1");
    }
}
