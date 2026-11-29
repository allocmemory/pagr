# pagr

Chat in the terminal, for groups that want off Slack and Discord. Built on
Matrix: end-to-end encrypted, federated, and Element on your phone works too.

Status: early. Login, encrypted rooms, servers (spaces), invites, replies,
edits, reactions, recovery, profile photos and per-server roles work in a
full-screen interface. The website and friend codes are next. See [spec.md](spec.md).

## Try it

```sh
cargo run -p pagr            # full screen; --dark for the dark theme
cargo run -p pagr -- --plain # line mode
```

Pick LOG IN, and pagr opens your server's page in the browser with a short
code. Approve it there and you're in. No password is typed into the terminal.

Arrows move everywhere, ↵ opens, ESC goes back, the mouse works too. ⌃K jumps
to any room or server, F10 opens the menu, ⌃Q quits.

Profile photos use your terminal's image protocol (kitty, iTerm2, sixel) and
fall back to half-blocks. If your terminal acts up at startup, set
`PAGR_IMAGES=halfblocks` to skip asking it.

## Run your own server

```sh
pagr server init
```

Asks for your domain (plus optional email and Cloudflare Turnstile keys for
open sign-up) and writes a folder with Synapse, the account service, Postgres,
the friend-code directory and Caddy with automatic HTTPS. Then
`docker compose up -d` in that folder. Without email, sign-up stays closed and
you add people with one command; the wizard prints it. `backup.sh` in the
folder backs everything up; its first lines show how to run it nightly.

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
