# pagr

Chat in the terminal, for groups that want off Slack and Discord. Built on
Matrix: end-to-end encrypted, federated, and Element on your phone works too.

Status: early. The core works (login, encrypted rooms, spaces, recovery); the
full-screen interface is next. See [spec.md](spec.md).

## Try it

```sh
cargo run -p pagr -- --plain --server matrix.org
```

You get a link and a short code. Open the link on any device, sign in, enter
the code, and pagr logs in. Type `/help` for commands.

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
