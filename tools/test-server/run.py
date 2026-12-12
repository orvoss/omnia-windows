#!/usr/bin/env python3
"""Runs omnia-core's integration tests (`core/tests/live.rs`) against a throwaway local Synapse.

The server is omnia-android's e2e Synapse (`tools/omnia/e2e/omnia_e2e/server.py`: named `omnia.test`, 127.0.0.1
only, no federation, a fake-bridge appservice for `@<bridge>bot` and `@<bridge>_<id>`), on its own port so it can run
next to omnia-android's nightly e2e run. It never touches omnia's server or the owner's account.

    python3 tools/test-server/run.py            # start the server, seed it, run the tests, stop
    python3 tools/test-server/run.py --hold     # keep the server up (prints the env to export) until ^C

Needs omnia-android checked out next to this repo, or `$OMNIA_ANDROID` pointing at it. The Synapse venv is cached in
`~/.cache/omnia-e2e` (shared with omnia-android).
"""

import argparse
import base64
import json
import os
import subprocess
import sys
import tempfile
import time
import urllib.parse
import urllib.request
from pathlib import Path

REPO = Path(__file__).resolve().parents[2]
ANDROID = Path(os.environ.get("OMNIA_ANDROID", REPO.parent / "omnia-android"))
sys.path.insert(0, str(ANDROID / "tools" / "omnia" / "e2e"))

from omnia_e2e import server as e2e  # noqa: E402

# Not omnia-android's 18008, so both can run at once.
PORT = int(os.environ.get("OMNIA_TEST_PORT", "18018"))
e2e.PORT = PORT
e2e.BASE_URL = f"http://127.0.0.1:{PORT}"


class Synapse(e2e.Synapse):
    def write_config(self):
        super().write_config()
        # omnia-android's config advertises the emulator's address (10.0.2.2) as the public URL, and Synapse hands that
        # out in login responses, which the SDK then switches to. Here the client is on the same machine.
        path = self.dir / "homeserver.yaml"
        config = json.loads(path.read_text())
        config["public_baseurl"] = e2e.BASE_URL + "/"
        path.write_text(json.dumps(config))

# A 64x64 JPEG: a group's picture.
PICTURE = base64.b64decode("/9j/4AAQSkZJRgABAgAAAQABAAD//gAQTGF2YzYyLjExLjEwMAD/2wBDAAgEBAQEBAUFBQUFBQYGBgYGBgYGBgYGBgYHBwcICAgHBwcGBgcHCAgICAkJCQgICAgJCQoKCgwMCwsODg4RERT/xABMAAEBAAAAAAAAAAAAAAAAAAAABQEBAQAAAAAAAAAAAAAAAAAAAAYQAQAAAAAAAAAAAAAAAAAAAAARAQAAAAAAAAAAAAAAAAAAAAD/wAARCABAAEADASIAAhEAAxEA/9oADAMBAAIRAxEAPwCCAu04AAAAAAAAAAAAAAAAAAAAAAAAAAAAAA//2Q==")


def upload(user, data, content_type):
    req = urllib.request.Request(f"{e2e.BASE_URL}/_matrix/media/v3/upload?user_id={urllib.parse.quote(user.id)}",
                                 data=data, method="POST")
    req.add_header("Content-Type", content_type)
    req.add_header("Authorization", f"Bearer {user.token}")
    with urllib.request.urlopen(req, timeout=30) as resp:
        return json.loads(resp.read())["content_uri"]


def bridged_group(server, network, name, members, picture, at):
    """A bridged group like mautrix-meta makes one: the bot creates it with the group's name and picture, the ghosts
    join, and one speaks (read, so it doesn't count as unread)."""
    bot = server.bridge_user(f"{network}bot", f"{network} bridge bot")
    ghosts = [server.bridge_user(f"{network}_{m.lower()}", m) for m in members]
    room = bot.create_room(name=name, invite=[server.tester.id, *(g.id for g in ghosts)])
    for ghost in ghosts:
        ghost.join(room)
    server.tester.join(room)
    bot.state(room, "m.room.avatar", {"url": upload(bot, picture, "image/jpeg"), "info": {"mimetype": "image/jpeg"}})
    server.tester.read_up_to(room, ghosts[0].send(room, "hi all", ts=at))
    return room


GHOST = {}


def seed(server):
    """What the tests expect to find: bridged chats on two networks, one with history."""
    now = int(time.time() * 1000)
    rooms = {}
    rooms["whatsapp"], alice = e2e.bridged_chat(server, "whatsapp", "alice", "Alice (WA)",
                                                [("hello from whatsapp", now - 120_000), ("second", now - 60_000)])
    # History a bridge backfills after newer messages: omnia shows it where it was sent, not where it was stored.
    alice.send(rooms["whatsapp"], "backfilled earlier", ts=now - 90_000)
    # Bridge housekeeping, which omnia hides.
    bot = server.bridge_user("whatsappbot", "whatsapp bridge bot")
    bot.send(rooms["whatsapp"], "", content={"msgtype": "m.notice", "body": "State update for +61400000000: CONNECTED"})
    rooms["telegram"], _ = e2e.bridged_chat(server, "telegram", "bob", "Bob", [("hello from telegram", now - 30_000)])
    # An Instagram group bridged twice and merged in omnia under a custom name:
    # the merged chat shows the main room's group picture.
    rooms["group"] = bridged_group(server, "instagram", "real group", ["Jenny", "Tom"], PICTURE, now - 200_000)
    rooms["group_again"] = bridged_group(server, "instagram", "real group", ["Jenny", "Tom"], PICTURE, now - 210_000)
    server.tester.set_account_data("app.omnia.merged_chats",
                                   {"chats": [{"rooms": [rooms["group"], rooms["group_again"]]}]})
    server.tester.set_account_data("app.omnia.chat_overrides",
                                   {"rooms": {rooms["group"]: {"name": "group tools"},
                                              rooms["group_again"]: {"name": "group tools"}}})
    # Alice's login, so a test can send as her and delete (deleted messages stay readable).
    GHOST.update(id=alice.id, token=alice.token)
    return rooms


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--hold", action="store_true", help="keep the server up until ^C instead of running the tests")
    parser.add_argument("cargo_args", nargs="*", help="extra arguments for `cargo test` (after --)")
    args = parser.parse_args()

    with tempfile.TemporaryDirectory(prefix="omnia-windows-live-") as tmp:
        server = Synapse(Path(tmp) / "synapse")
        try:
            print(f"Starting Synapse on 127.0.0.1:{PORT}…", flush=True)
            server.start()
            rooms = seed(server)
            env = {
                "OMNIA_TEST_HOMESERVER": e2e.BASE_URL,
                "OMNIA_TEST_SERVER_NAME": e2e.SERVER_NAME,
                "OMNIA_TEST_USER": e2e.TESTER,
                "OMNIA_TEST_PASSWORD": e2e.TESTER_PASSWORD,
                "OMNIA_TEST_ROOMS": json.dumps(rooms),
                "OMNIA_TEST_GHOST": json.dumps(GHOST),
                "OMNIA_DATA_DIR": str(Path(tmp) / "data"),
            }
            if args.hold:
                for key, value in env.items():
                    print(f"export {key}='{value}'")
                print("Ready. ^C to stop.", flush=True)
                while True:
                    time.sleep(60)
            cmd = ["cargo", "test", "-p", "omnia-core", "--features", "test-server", "--test", "live", *args.cargo_args,
                   "--", "--test-threads=1"]
            return subprocess.run(cmd, cwd=REPO, env={**os.environ, **env}).returncode
        except KeyboardInterrupt:
            return 0
        finally:
            server.stop()
            log = Path(tmp) / "synapse" / "synapse.log"
            if log.exists():
                out = REPO / "target" / "live-synapse.log"
                out.parent.mkdir(exist_ok=True)
                out.write_text(log.read_text())


if __name__ == "__main__":
    sys.exit(main())
