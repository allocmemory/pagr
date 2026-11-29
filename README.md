# pagr

Chat in the terminal, for groups that want off Slack and Discord. Built on
Matrix: end-to-end encrypted, federated, and Element on your phone works too.

Status: early. Login, encrypted rooms, servers (spaces), invites, replies,
edits, reactions and recovery work in a full-screen interface. Profiles,
photos and friend codes are next. See [spec.md](spec.md).

## Try it

```sh
cargo run -p pagr            # full screen; --dark for the dark theme
cargo run -p pagr -- --plain # line mode
```

Pick LOG IN, and pagr opens your server's page in the browser with a short
code. Approve it there and you're in. No password is typed into the terminal.

Arrows move everywhere, ↵ opens, ESC goes back, the mouse works too. ⌃K jumps
to any room or server, F10 opens the menu, ⌃Q quits.

## Develop

```sh
./server/dev/up.sh          # Synapse + MAS + Postgres on localhost:18008
PAGR_DEV_SERVER=http://localhost:18008 cargo test --workspace
./server/dev/down.sh --wipe # stop and delete everything
```

Test users `alice`, `bob` and `carol` (password `pagr-test-pass`) are seeded on
the dev server. `PAGR_SECRETS_FILE` and `PAGR_DATA_DIR` keep a test run out of
your real Keychain and data folder.

## Layout

- `crates/pagr-core`: everything Matrix, no UI. The UI sends `Cmd`s and gets
  `Event`s.
- `crates/pagr`: the terminal app.
- `server/dev`: local server for development and CI.

## License

AGPL-3.0-only.
