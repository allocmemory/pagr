# pagr

A chat app that lives in the terminal, for groups that want off Slack and Discord.

## Overview

pagr is a Matrix client for the terminal, plus a website and a hosted server at
pagr.chat. It keeps the terminal, but it isn't an engineer's tool: no vim
modes, mouse works, arrow keys move everywhere, every action is on screen, and
the first run walks you through sign-up. Anyone who can paste one install line
can use it.

**Navigation.** Arrows move through every list, table and menu: `↑ ↓` pick a
row, `← →` change pages or move between panes (sidebar ↔ messages ↔ input),
`↵` opens, `ESC` goes back. Mouse and arrows always do the same thing, and
nothing needs a hidden shortcut.

Two ways in:

- **Hosted.** Sign up at account.pagr.chat, get `@you:pagr.chat`, install the
  app, log in. We run the server. Free, with limits.
- **Self-hosted.** `pagr server init` brings up your own pagr server for your
  group or company, using the same bundle we run. This is the v0.1 audience:
  people replacing Slack or Discord with something they own.

It's Matrix underneath, so encryption, federation and Element on phones work
from day one. pagr adds the terminal client, the look, friend codes, and the
onboarding.

**Look.** In the spirit of sacred.computer: everything monospace, black on white
(dark mode too), square windows with a 1-column drop shadow, titles set into the
border (`┌─ RESULTS [Page 1 of 5] ─┐`), a gray header bar on tables, key hints as
buttons (`ESC EXIT`, `← PREV`, `→ NEXT`), and a `✶ FILE EDIT VIEW HELP` menu bar.
Your own messages are green blocks aligned right with a tip; everyone else's are
plain text on the left. The website and the terminal app look like the same
thing. We build our own components and copy no code, fonts or assets. No public
credit line.

**Pieces.**

- **`pagr` client.** Rust, matrix-rust-sdk 0.20, ratatui. macOS (Keychain) and
  Linux (Secret Service, falling back to an encrypted file) at v0.1; Windows
  later, WSL works. Encrypted SQLite store. Logs in through the account service
  (OIDC device flow), so a password is never typed into the terminal.
- **Website.** `pagr.chat` is a Zola static site on Cloudflare: landing,
  download, docs. `pagr.chat/@name` is a public profile page (photo, name, and
  your friend code if you turn that on) served by a Cloudflare Worker that
  reads the Matrix profile.
- **Account service.** `account.pagr.chat` is MAS with pagr-styled templates:
  sign-up, log in, email verify, password, sessions, delete account. A small
  profile editor page there signs in through MAS and sets name and photo
  through the Matrix API. MAS itself doesn't manage profiles.
- **Server bundle.** One docker compose: Synapse, MAS, Postgres,
  `pagr-directory` (friend codes, small Rust service), Caddy (TLS,
  `.well-known`). Hosted on a Hetzner CX32-class box (~$15/month), nightly
  Postgres + media backups to object storage, kept 30 days.

**Screens (client).**

- **Welcome.** First run: `WELCOME TO PAGR` panel with `LOG IN` /
  `CREATE ACCOUNT`. Either opens account.pagr.chat in the browser and shows a
  short code; the app logs in when you approve. Then a required step to save
  your recovery key.
- **Switcher.** Spaces (servers) and their channels as a results table: gray
  header row, NAME / KIND / UNREAD / LAST, paged, `ESC EXIT ← PREV → NEXT`.
  `⌃K` opens it from anywhere.
- **Chat.** Left: people or channels, each with an avatar block and a one-line
  preview. Double rule. Right: messages, and a `Message` input with a block
  cursor. Header: room name, `░ ENCRYPTED`, and `[ CALL ]`.
- **Requests.** Friend requests and invites from people you don't know land
  here, not in your chat list.
- **Profile / members.** A row of avatar photos, then a list: photo, NAME IN
  CAPS, role underneath. Your own profile shows your friend code big.
- **Roles.** Per space: you can be `Webmaster` in one server and
  `Staff Janitor` in another. Stored as a `chat.pagr.role` state event
  (state key `user/` + user ID; a bare user ID is reserved for that user) in
  each space; set by space admins, or by yourself if the space allows it.
- **Panels.** Room info, settings and errors are titled boxes like
  `SACRED CLI / TEMPLATE`: PROJECT / VERSION / STATUS rows.

**Friend codes.** Like BBM PINs: every account gets a random 7-digit code, e.g.
`5343456`, easy to read out loud. A code from another pagr server is written
`5343456@acme.chat`; a bare code means your own server. Type it under
`FILE → ADD FRIEND` and press `↵ SEND REQUEST`; you see `REQUEST SENT`, never
whose code it was.

- The request is held by the target's `pagr-directory` (Rust, SQLite, served
  at `/_pagr/v1` next to the homeserver; callers prove who they are with their
  Matrix token, checked through the homeserver's whoami).
- The owner sees who's asking in `REQUESTS`. Accepting creates the DM from
  their side, so your client learns their identity only then.
- Codes can be rolled from your profile; the old one stops working right away.
- Later, not in v0.1: cross-server codes (`code@server`, your directory
  forwarding to theirs through `.well-known`), and a notice from
  `@pagr:<server>` so Element users know a request is waiting.

**Voice.** Not in the terminal. `[ CALL ]` opens the room in Element Web in the
browser, where the call button is. The header shows `● 3 IN CALL` while one is
running.

**Photos in the terminal.** Kitty graphics protocol where supported (kitty,
Ghostty, WezTerm), iTerm2 inline images where that's available, otherwise
half-block `▀` rendering at 2 pixels per cell. Avatars are 4×2 cells in lists,
8×4 on profiles.

**Hosted rules.**

- Sign-up: username + email + password, Cloudflare Turnstile, email code. 5
  sign-ups per hour per IP. New accounts send at most 50 messages an hour on
  their first day.
- Federation on: pagr.chat talks to matrix.org and any Matrix server. Rooms
  created in pagr get server ACLs; shared ban lists apply.
- Free tier: 2 GB of media per account, rooms up to 500 members, history kept
  forever. A paid tier (custom domain, bigger rooms) comes later. Self-hosting
  is always free.

**License.** AGPL-3.0 for the client, `pagr-directory` and the server bundle.
The website repo stays private. The name and logo aren't licensed.

## Tests (if applicable)

- **Core:** OIDC login, restore, sync, send, reply, edit, react and redact
  against the compose bundle in Docker. Runs in CI.
- **E2EE:** two clients in one encrypted room; the message decrypts on the other
  side; a new device recovers history with the recovery key.
- **UI:** ratatui `TestBackend` snapshot tests per screen at 80×24 and 160×48,
  light and dark.
- **Navigation:** every screen can be reached and used with arrows, `↵` and
  `ESC` alone. Scripted key runs, no mouse.
- **Friend codes:** same-server and cross-server: send → request shows for the
  owner → accept → DM on both sides; the sender never sees the owner before
  accepting; a rolled code stops resolving; the 21st lookup in an hour is
  refused.
- **Federation:** a matrix.org account joins a pagr room and DMs a pagr user;
  the stranger's invite lands in `REQUESTS`.
- **Photos:** snapshot the half-block fallback; check by hand in kitty, Ghostty
  and iTerm2.
- **Website:** sign-up → Turnstile → email code → profile editor sets a photo →
  `pagr.chat/@name` shows it → the client logs in. Playwright against staging.
- **Limits:** the 6th sign-up from one IP in an hour and the 51st message from a
  day-old account are refused; an upload past 2 GB is refused.
- **Self-host:** `pagr server init` on a fresh VM reaches a working sign-up in
  under 10 minutes, scripted.
- **Backups:** restore last night's backup to a scratch box and log in.

## Effort level

High. Three products (client, site, server) sharing one identity system. Build
in milestones, and ship the client first against matrix.org (it also runs MAS,
so the OIDC login is the same) so pagr is usable before our server exists.

## Token budget

Estimates, edit freely:

| Milestone | Scope | Budget |
|---|---|---|
| M1 | Client core: OIDC login, sync, rooms, timeline, send | 2M |
| M2 | Client UI: welcome, switcher, chat, requests, menu bar, themes | 2M |
| M3 | Profiles + photos (profile editor, terminal render) | 1M |
| M4 | Website: Zola site, MAS templates, profile Worker, docs | 1.5M |
| M5 | Server bundle, `pagr-directory`, hosted launch, `pagr server init` | 2M |
| | **Total** | **8.5M** |

## Diagram (if applicable)

```
 pagr (terminal) ──┐
 Element (phone) ──┼──▶ caddy  TLS · .well-known ─┬──▶ synapse ◀──────▶ postgres
 browser ──────────┘                              │       ▲
                                                  │       │ OIDC
                                                  ├──▶ mas  account.pagr.chat
                                                  │       sign-up · login · email · sessions
                                                  │       profile editor
                                                  └──▶ pagr-directory
                                                          friend codes · requests
                                                          ◀──▶ other servers' directories

 pagr.chat          Zola on Cloudflare: landing · download · docs
 pagr.chat/@name    Cloudflare Worker: public profile from the Matrix profile
 hosted             Hetzner, one compose bundle, nightly backups
 self-hosted        `pagr server init` runs the same bundle
```

## Open questions

Decided 2026-11-29:

| Question | Decision | Lost, and why |
|---|---|---|
| Homeserver | Synapse + MAS, hosted and self-host | Tuwunel: light, but web sign-up/OIDC unproven |
| Domain | pagr.chat (still to register) | den.chat, taken |
| Sign-up | Open: email + Turnstile + rate limits | Invite-only: fights "invites everyone" |
| Federation | On at launch, stranger invites to `REQUESTS` | Closed: pagr becomes an island |
| Friend codes | 7 digits per server, `code@server` across | 8-hex BBM PINs: harder to say |
| Platforms | macOS + Linux at v0.1 | macOS-only: locks out self-hosters |
| License | AGPL-3.0 | MIT: allows closed hosted forks |
| Pricing | Free with limits, paid tier later | Paid at launch: kills growth |
| Voice | `[ CALL ]` → Element Call | Terminal audio: weeks of work, poor UX |
| Website | Zola + MAS templates + profile Worker | Custom web app: we'd own auth code |
| Hosting | Hetzner VPS, ~$15/month | Fly/AWS: 3–5× the cost |
| sacred.computer | Own components, no public credit | Footer credit |
| Account creation | Web, launched from the app; OIDC device flow | Password in terminal: no captcha there |
| Roles | Per space, `chat.pagr.role` state event keyed `user/@id` | One global role: servers expect their own |
| Backup domains | pagr.chat only | pagr.sh / getpagr.com: no brand to protect yet |

Nothing open.

## Desired output

v0.1 is done when:

- `brew install pagr`, `curl … | sh`, a `.deb` and an AUR package install the
  client on macOS and Linux.
- First run shows `WELCOME TO PAGR`; log in or create an account through
  account.pagr.chat, then save the recovery key.
- Welcome, switcher, chat, requests, profile and panel screens match the look
  above, light and dark, with arrows and mouse.
- You can create a server (space), add channels, invite by `@name`, link or
  friend code, and join from an invite.
- Messages support reply, edit, delete, react and send file; photos render.
- Friend codes work on one server and across two.
- pagr.chat (landing, download, docs), account.pagr.chat (sign-up, login,
  profile editor) and `pagr.chat/@name` are live.
- The hosted server is live on Hetzner with backups, and `pagr server init`
  brings up a self-hosted one.
- Source is public under AGPL-3.0.

## Edge cases

- **Lost recovery key.** Old encrypted history can't be read on a new device.
  Make saving the key a required setup step, and never claim history is
  recoverable when it isn't.
- **Unverified sessions.** A clear banner, not a silent failure. "Can't decrypt"
  messages say why.
- **Device-flow login never approved.** The code expires after 10 minutes; the
  welcome panel offers `TRY AGAIN`.
- **No browser (SSH session).** Show the URL and code to open on any device.
- **Small terminals.** Under 100 columns the sidebar folds into the switcher.
  Under 60×20, show a "make the window bigger" panel.
- **No truecolor / no image protocol.** Fall back to 256 colors and half-block
  photos, then to initials in a box.
- **No keyring on Linux.** Use the encrypted-file fallback and say so once.
- **Emoji and wide characters.** unicode-width everywhere; emoji in names never
  break table columns.
- **Offline / flaky network.** Local echoes with `SENDING` / `FAILED` badges and
  retry; the app stays readable offline.
- **Two devices.** Same account in pagr and Element at once: read state, edits
  and reactions stay in sync.
- **Federated users.** Someone from matrix.org in a pagr room has no pagr role
  or friend code; fall back to their Matrix display name and avatar.
- **Federated spam.** Stranger invites go to `REQUESTS`; ban lists and server
  ACLs apply; one click blocks a whole server for you.
- **Account deletion.** Deleting at account.pagr.chat deactivates the Matrix
  account, removes the photo and friend code, and says plainly that sent
  messages stay with the people who received them.
- **Photos.** Strip EXIF on upload, cap size, re-encode. Only render media from
  room members.
- **Media quota.** At 2 GB, uploads are refused with a clear message; old media
  is never deleted silently.
- **Friend-code guessing.** 7 digits can be brute-forced. Cap lookups at 20 an
  hour per account, never reveal the owner before they accept, and let people
  roll their code. Repeated misses lock adding for a day.
- **Cross-server codes.** The other server has no `pagr-directory`: say "that
  server doesn't use pagr codes". A directory that floods requests gets cut off
  by ours.
- **Request spam.** Ignored requests expire after 30 days. Blocking someone
  also blocks requests from them, even after they roll their code.
- **Code collisions.** Generate, check for uniqueness, retry; a code that was
  rolled away isn't reissued for 90 days.
- **Usernames.** Lowercase, no lookalike Unicode; `admin`, `support`, `pagr` and
  similar are reserved.
- **Server loss.** A dead Hetzner box is restored from last night's backup;
  at most a day of media and messages can be lost, and the status page says so.
