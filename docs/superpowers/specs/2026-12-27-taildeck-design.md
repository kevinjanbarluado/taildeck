# TailDeck design

Status: approach and design approved in conversation, 2026-12-27.

## Intent
A small, polished terminal app for sending and collecting files over Tailscale on Linux, macOS and Windows. It is a portfolio piece that should also be useful day to day.

## Goals
- Show devices, with online state, system and address.
- Browse local files, tick several, and send them to the selected device.
- Press `g` to move received files from the Tailscale inbox into Downloads, never overwriting.
- `--demo` runs with made-up devices and never calls Tailscale.
- Clear messages when Tailscale is missing or off, a device can't receive, or permission is missing.
- Tests, and a README with a demo recording.

## Non-goals (first version)
Folder sending, login, Tailscale settings, browsing another device's disk, installers, code signing.

## Failure even if it "works"
Losing or overwriting a file, freezing during a transfer, or leaking real device names in published screenshots.

## Approaches
| Approach | Trade-off |
|---|---|
| **Rust + Ratatui (picked)** | Stable, already installed, can run `tailscale`. |
| Blood + Batatui | Eye-catching, but early pre-alpha with frequent breaking changes. |
| Rattle web page | Interesting proofs, but no UI, can't run `tailscale`, 4-6 hour toolchain build. |

Talk to Tailscale through its command line, not its local socket: the commands are documented, and it is less code.

## Facts checked on this machine (Tailscale 1.106.6)
- `tailscale status --json` has `BackendState` and `Peer`, a map whose values include `HostName`, `DNSName`, `TailscaleIPs`, `OS`, `Online`, `TaildropTarget`, `NoFileSharingReason`.
- `TaildropTarget` was 1 for the online peer and 5 for offline ones.
- `tailscale file cp <files...> <target>:` sends. `--update-interval=0` turns off progress.
- `tailscale file get --conflict=rename <dir>` adds a number instead of overwriting. The default is `skip`.
- An operator user is set, so sending should not need root here. Others may need `sudo tailscale set --operator=$USER`.

## Screen
```
┌ TailDeck ─────────────── connected ┐
│ DEVICES        │ FILES ~/Downloads │
│ ● laptop       │ [x] photo.jpg     │
│ ● phone        │ [ ] notes.pdf     │
│ ○ server       │     music/        │
├────────────────┴───────────────────┤
│ ✓ photo.jpg → phone                │
│ s send  g get inbox  / search  q   │
└────────────────────────────────────┘
```
Tab switches panes; arrows or j/k move; Enter opens a folder; Backspace goes up; Space ticks; `s` sends; `g` gets; `/` searches; `r` refreshes; `q` quits.

## Rules
- Only online devices with `TaildropTarget` 1 can receive. Tailscale before 1.82 has no such field; then any online device without a `NoFileSharingReason` can be tried.
- One transfer job at a time, on a background thread. Each file is reported separately; one failure doesn't stop the rest.
- Quitting mid-transfer needs a second `q`, which stops the transfer.
- Ticks survive searching but clear on changing folder. Hidden files are not shown unless `.` turns them on.
- Devices refresh every 5 seconds without moving the selection off the chosen device.

## Platforms (added 2026-12-27 at the user's request)
- Release archives for Linux x86-64 (static), macOS arm64 and x86-64, and Windows x86-64, with SHA-256 checksums, built by GitHub Actions from a `v*` tag.
- Linux: `g` runs `tailscale file get`. macOS and Windows: Tailscale's docs say received files go to Downloads by themselves, so `g` says that and refreshes the file list. Homebrew's Tailscale on macOS keeps files until `tailscale file get`, so `g` mentions that there.
- macOS: look for `tailscale` on PATH, then `/Applications/Tailscale.app/Contents/MacOS/Tailscale`, with `TAILSCALE_BE_CLI=1`. Send the file through standard input (`--name <name> -`), since the App Store build may not be allowed to read the file itself.
- Windows: look on PATH, then `C:\Program Files\Tailscale\tailscale.exe`.
- Tailscale's docs only show `file cp` for Linux. Real sending on macOS and Windows is untested here, and the README must say so.
- Builds are unsigned, so macOS and Windows may warn on first launch.

## Left to the builder
Colours, spacing and exact wording not fixed by the plan.
