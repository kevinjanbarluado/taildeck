# TailDeck

Send and collect files over [Tailscale](https://tailscale.com), from your terminal.

![TailDeck sending two files, searching and showing hidden files](docs/demo.gif)

- See which of your devices are online.
- Browse, search and tick files, then send them all with one key.
- Collect files sent to you. Nothing is ever overwritten.
- Transfers run in the background, and one failed file doesn't stop the rest.

## Install

Download the file for your system from the [latest release](https://github.com/kevinjanbarluado/taildeck/releases/latest) and unpack it.

| System | File |
|---|---|
| Linux (x86-64) | `linux-x86_64.tar.gz` |
| macOS (Apple silicon) | `macos-arm64.tar.gz` |
| macOS (Intel) | `macos-x86_64.tar.gz` |
| Windows (x86-64) | `windows-x86_64.zip` |

The apps aren't signed, so macOS or Windows may warn you the first time. `SHA256SUMS` lets you check a download.

Or build it with [Rust](https://rustup.rs) 1.88 or later:

```sh
cargo install --git https://github.com/kevinjanbarluado/taildeck
```

## Use

Try it without Tailscale. The devices are made up and nothing is sent:

```sh
taildeck --demo
```

Then run it for real, with Tailscale connected on both devices:

```sh
taildeck                  # starts in Downloads
taildeck --dir ~/Pictures
```

| Key | What it does |
|---|---|
| `↑` `↓` or `k` `j` | Move |
| `Space` | Tick a file |
| `Tab` | Switch between devices and files |
| `s` | Send the ticked files to the selected device |
| `g` | Save files sent to you into Downloads |
| `/` | Search. `Enter` keeps the search, `Esc` clears it |
| `.` | Show or hide hidden files |
| `Enter`, `Backspace` | Open a folder, go up |
| `r` | Refresh |
| `q` | Quit. Press it twice to stop a running transfer |

## Good to know

- **Tested on:** real sending has been tried from Linux only. The macOS and Windows versions are built and tested automatically, but haven't been tried with real transfers. [Reports are welcome](https://github.com/kevinjanbarluado/taildeck/issues).
- **Receiving on macOS and Windows:** the Tailscale app saves files to Downloads by itself, so `g` only refreshes the list. If you use Homebrew's Tailscale on a Mac, run `tailscale file get ~/Downloads` instead.
- **No Downloads folder on Linux:** `g` saves into your home folder.
- **"Permission needed" on Linux:** run `sudo tailscale set --operator=$USER` once.
- **A device says "no file sharing":** turn on **Send Files** in the General settings of your [Tailscale admin page](https://login.tailscale.com/admin/settings/general). Tailscale only sends files between your own devices.
- **What it can't do:** send folders, or browse files on another device.

## How it works

TailDeck is written in Rust with [Ratatui](https://ratatui.rs) and runs the `tailscale` program you already have.

| File | What it does |
|---|---|
| `src/app.rs` | Turns keys and results into state changes. No drawing, so it's easy to test |
| `src/worker.rs` | Runs transfers on a background thread |
| `src/tailscale.rs`, `src/demo.rs` | The real and made-up networks, behind one trait |
| `src/files.rs` | The file list |
| `src/ui.rs` | Draws the screen |

Run the tests with `cargo test`. They never contact Tailscale.

TailDeck isn't made by or connected with Tailscale Inc.

## License

[MIT](LICENSE)
