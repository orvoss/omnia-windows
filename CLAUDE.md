# omnia-windows

The desktop omnia client (Windows, macOS, and Linux, one codebase). **Read `docs/PLAN.md` first** and keep its status
and checklist up to date. Also read omnia-server's `docs/PLAN.md` (phase 4) and `docs/ACCOUNT_DATA.md`, and
omnia-android's `CLAUDE.md` ("Omnia changes to upstream" is the feature list to match) and `KNOWN_GAPS.md`.

## Omnia facts

- Server config (homeserver URL, server name, account-data namespace, and KLIPY API key) is configured at runtime
  via `<data_dir>/server.json` or the server's `/_omnia/provision/client-config` endpoint. Never hardcode personal
  URLs, domains, namespaces, or API keys in this repo.
- Bridge bots are `@<network>bot:<server_name>`.
- Write "omnia" in lowercase wherever it shows to the user.
- UI capitalisation (all omnia apps): use **Title Case** (minor words like `and`, `in`, `on`, `of`, `over`, `the`, `to`
  lowercase unless first or last) for settings row titles, toggle/option labels, section headers, permission row titles,
  and comma-separated settings summary lists (e.g. `Clipboard Sync`, `Always-On Status Notification`, `Start on Device
  Restart`, `Colours and Chat Style`, `Sounds, Networks, Mentions`). Use **sentence case** for descriptions, hints,
  button labels, toasts, and notification bodies, keeping feature/setting names in Title Case when referenced.
- Account data formats (`<namespace>.*`, default `app.omnia.*` in tests) are specified in omnia-server's
  `docs/ACCOUNT_DATA.md`. Read and write exactly those formats, keep unknown keys, and update the spec (bumping its
  version if older readers would break) when a format changes.

## Git

- `origin` = `orvoss/omnia-windows`, branch `main`.
- License is AGPL-3.0: anyone given a build must be able to get the source.
