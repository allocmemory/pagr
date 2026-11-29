# pagr

A chat app that lives in the terminal, for groups that want off Slack and Discord.

## Overview

pagr is a Matrix client for the terminal, plus a website and a hosted server. It
keeps the terminal, but it isn't an engineer's tool: no vim modes, mouse works,
arrow keys move everywhere, every action is on screen, and the first run walks
you through sign-up. Anyone who can paste one install line can use it.

**Navigation.** Arrows move through every list, table and menu: `↑ ↓` pick a
row, `← →` change pages or move between panes (sidebar ↔ messages ↔ input),
`↵` opens, `ESC` goes back. Mouse and arrows always do the same thing, and
nothing needs a hidden shortcut.

Two ways in:

- **Hosted.** Sign up on the website, get `@you:pagr.chat`, install the app, log
  in. We run the server.
- **Self-hosted.** One command brings up your own pagr server for your group or
  company. This is the v0.1 audience: people replacing Slack or Discord with
  something they own.

It's Matrix underneath, so encryption, federation and Element on phones work
from day one. pagr adds the terminal client, the look, and the onboarding.

**Look.** In the spirit of sacred.computer: everything monospace, black on white
(dark mode too), square windows with a 1-column drop shadow, titles set into the
border (`┌─ RESULTS [Page 1 of 5] ─┐`), a gray header bar on tables, key hints as
buttons (`ESC EXIT`, `← PREV`, `→ NEXT`), and a `✶ FILE EDIT VIEW HELP` menu bar.
Your own messages are green blocks aligned right with a tip; everyone else's are
plain text on the left. The website and the terminal app look like the same
thing.

**Pieces.**

- `pagr` client: Rust, matrix-rust-sdk 0.20, ratatui. Login token and store key
  in the macOS Keychain, encrypted SQLite store.
- Website: landing, sign-up, log in, profile (name, role, photo), download,
  docs. Black/white, same components as the app.
- Hosted server: homeserver + auth service + Postgres + media store.
- `pagr server`: the self-host bundle (compose file + setup wizard).

**Screens (client).**

- **Switcher.** Spaces (servers) and their channels as a results table: gray
  header row, NAME / KIND / UNREAD / LAST, paged, `ESC EXIT ← PREV → NEXT`.
  `⌃K` opens it from anywhere.
- **Chat.** Left: people or channels, each with an avatar block and a one-line
  preview. Double rule. Right: messages, and a `Message` input with a block
  cursor.
- **Profile / members.** A row of avatar photos, then a list: photo, NAME IN
  CAPS, role underneath.
- **Panels.** Room info, settings and errors are titled boxes like
  `SACRED CLI / TEMPLATE`: PROJECT / VERSION / STATUS rows.

**Friend codes.** Like BBM PINs: every account gets a short code, e.g.
`5343456`, shown big on your profile and easy to read out loud. Type someone's
code under `FILE → ADD FRIEND` and they get a request; when they accept, you're
friends and a DM opens. You never have to share or type a full Matrix ID. The
pagr server keeps a small code → user directory next to the homeserver, and
the request is an ordinary DM invite carrying a pagr marker, so Element users
still see a normal invite.

- Codes are random, not sequential, and you can roll a new one from your
  profile; the old one stops working right away.
- Entering a code doesn't reveal whose it is until they accept: you see
  `REQUEST SENT`, never their name.
- Codes are 7 digits on the hosted server (10M codes); self-hosted servers use
  the same format.

**Photos in the terminal.** Kitty graphics protocol where supported (kitty,
Ghostty, WezTerm), iTerm2 inline images where that's available, otherwise
half-block `▀` rendering at 2 pixels per cell. Avatars are 4×2 cells in lists,
8×4 on profiles.

## Tests (if applicable)

- **Core:** login, restore, sync, send, reply, edit, react and redact against a
  local homeserver in Docker. Runs in CI.
- **E2EE:** two clients in one encrypted room; the message decrypts on the other
  side; a new device recovers history with the recovery key.
- **UI:** ratatui `TestBackend` snapshot tests per screen at 80×24 and 160×48,
  light and dark.
- **Navigation:** every screen can be reached and used with arrows, `↵` and
  `ESC` alone. Scripted key runs, no mouse.
- **Friend codes:** add by code → request → accept → DM exists on both sides;
  a rolled code stops resolving; the 21st lookup in an hour is refused.
- **Photos:** snapshot the half-block fallback; check by hand in kitty, Ghostty
  and iTerm2.
- **Website:** sign-up → verify email → set profile photo → log in with the
  client, end to end with Playwright against staging.
- **Self-host:** `pagr server init` on a fresh VM reaches a working sign-up in
  under 10 minutes, scripted.

## Effort level

High. Three products (client, site, server) sharing one identity system. Build
in milestones, and ship the client first against matrix.org so it's usable
before our server exists.

## Token budget

Estimates, edit freely:

| Milestone | Scope | Budget |
|---|---|---|
| M1 | Client core: login, sync, rooms, timeline, send | 2M |
| M2 | Client UI: switcher, chat, menu bar, themes | 2M |
| M3 | Profiles + photos (site upload, terminal render) | 1M |
| M4 | Website: landing, sign-up, login, profile, docs | 1.5M |
| M5 | Hosted server + `pagr server` self-host bundle | 1.5M |
| | **Total** | **8M** |

## Diagram (if applicable)

```
                      ┌─────────────────────────── pagr server ──────────────────────────┐
 ┌─ pagr (terminal) ─┐│                                                                  │
 │ ratatui UI        ││  ┌─ homeserver ───┐    ┌─ auth service ───┐    ┌─ media ───────┐ │
 │ matrix-rust-sdk   ├┼─▶│ rooms, spaces  │◀──▶│ sign-up, login,  │    │ avatars,      │ │
 │ Keychain + SQLite ││  │ sync, E2EE     │    │ email verify,    │    │ uploads       │ │
 └───────────────────┘│  └───────▲────────┘    │ sessions (OIDC)  │    └───────────────┘ │
 ┌─ Element (phone) ─┐│          │             └────────▲─────────┘                      │
 │ same rooms        ├┼──────────┘                      │              ┌─ Postgres ────┐ │
 └───────────────────┘│                                 │              └───────────────┘ │
 ┌─ website ─────────┐│                                 │                                │
 │ landing, sign-up, ├┼─────────────────────────────────┘                                │
 │ profile, docs     ││                                                                  │
 └───────────────────┘└──────────────────────────────────────────────────────────────────┘
          hosted: we run one     ·     self-hosted: `pagr server init` runs one for you
```

## Open questions

1. **Homeserver.** Synapse + MAS (what matrix.org runs: mature, ~2 GB RAM) or
   Tuwunel/Continuwuity (Rust, ~200 MB, but web sign-up/OIDC support is
   unproven). Leaning Synapse + MAS for hosted; revisit for self-host.
2. **Domain.** `pagr.chat` is the name. Register it, plus `pagr.sh` or
   `getpagr.com` as backups, before M4: user IDs (`@you:pagr.chat`) can never
   change. The npm name `pagr` is taken; doesn't matter for a Rust binary.
3. **Hosted pricing.** Free tier limits (storage, room size)? A box for the
   first ~500 users is about $20/month.
4. **Sign-up abuse.** An open hosted server attracts spam. Email verification
   plus a captcha (which one?), or invite-only at launch?
5. **Federation.** Federate with matrix.org on day one, or stay closed until
   moderation tools exist?
6. **Platforms.** macOS first (Keychain). Linux at v0.1 too (Secret Service)?
   Windows later?
7. **License.** Client open source: MIT, or GPL like 0xTerm? Server bundle the
   same?
8. **Sacred aesthetic.** Copy the look, not the code or assets. Credit
   sacred.computer on the site? Check its license first.
9. **Friend codes across servers.** A code only means something on the server
   that issued it. Codes from other servers could look like `5343456@acme.chat`,
   or stay one-server only in v0.1. Also: digits only (easy to read out loud),
   or 8 hex like the original BBM PINs (`2A3B4C5D`)?
10. **Voice.** Out of scope in the terminal. Link out to Element Call, or leave
   it out?

## Desired output

v0.1 is done when:

- `brew install pagr` (and a curl one-liner) installs the client.
- First run offers **Log in** or **Create account** (opens the website), then
  asks for the recovery key to set up encryption.
- Switcher, chat, profile and panel screens match the look above, light and
  dark.
- You can create a server (space), add channels, invite by `@name` or link, and
  join from an invite.
- Messages support reply, edit, delete, react and send file; photos render.
- Every account has a friend code, and adding a friend by code works end to end.
- The website handles sign-up with email verification, login, profile with
  photo, download and docs.
- One hosted server is live, and `pagr server init` brings up a self-hosted one.

## Edge cases

- **Lost recovery key.** Old encrypted history can't be read on a new device.
  Make saving the key a required setup step, and never claim history is
  recoverable when it isn't.
- **Unverified sessions.** A clear banner, not a silent failure. "Can't decrypt"
  messages say why.
- **Small terminals.** Under 100 columns the sidebar folds into the switcher.
  Under 60×20, show a "make the window bigger" panel.
- **No truecolor / no image protocol.** Fall back to 256 colors and half-block
  photos, then to initials in a box.
- **Emoji and wide characters.** unicode-width everywhere; emoji in names never
  break table columns.
- **Offline / flaky network.** Local echoes with `SENDING` / `FAILED` badges and
  retry; the app stays readable offline.
- **Two devices.** Same account in pagr and Element at once: read state, edits
  and reactions stay in sync.
- **Federated users.** Someone from matrix.org in a pagr room has no pagr role;
  fall back to their Matrix display name and avatar.
- **Account deletion.** Deleting on the website deactivates the Matrix account
  and removes the photo, and says plainly that sent messages stay with the
  people who received them.
- **Photos.** Strip EXIF on upload, cap size, re-encode. Only render media from
  room members.
- **Friend-code guessing.** 7 digits can be brute-forced. Cap lookups at 20 an
  hour per account, never reveal the owner before they accept, and let people
  roll their code. Repeated misses lock adding for a day.
- **Request spam.** Ignored requests expire after 30 days. Blocking someone
  also blocks requests from them, even after they roll their code.
- **Code collisions.** Generate, check for uniqueness, retry; a code that was
  rolled away isn't reissued for 90 days.
- **Usernames.** Lowercase, no lookalike Unicode; `admin`, `support`, `pagr` and
  similar are reserved.
