# TailDeck design

Status: approach and design approved in conversation, 2026-12-27.

## Intent
A small, polished terminal app for sending and collecting files over Tailscale on Linux. It is a portfolio piece that should also be useful day to day.

## Goals
- Show devices, with online state, system and address.
- Browse local files, tick several, and send them to the selected device.
- Press `g` to move received files from the Tailscale inbox into Downloads, never overwriting.
- `--demo` runs with made-up devices and never calls Tailscale.
- Clear messages when Tailscale is missing or off, a device can't receive, or permission is missing.
- Tests, and a README with a demo recording.

## Non-goals (first version)
Folder sending, login, Tailscale settings, browsing another device's disk, Windows and macOS.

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
- Only online devices with `TaildropTarget` 1 can receive.
- One transfer job at a time, on a background thread. Each file is reported separately; one failure doesn't stop the rest.
- Quitting mid-transfer needs a second `q`, which stops the transfer.
- Ticks survive searching but clear on changing folder. Hidden files are not shown.
- Devices refresh every 5 seconds without moving the selection off the chosen device.

## Left to the builder
Colours, spacing and exact wording not fixed by the plan.
