//! Talks to the real Tailscale through its command line.

use crate::{
    backend::Backend,
    model::{Device, Network, parse_status},
};
use anyhow::{Context, Result, bail, ensure};
use std::{
    env,
    ffi::{OsStr, OsString},
    fs::{self, File},
    io::{self, Read},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{Mutex, MutexGuard, PoisonError},
    thread,
    time::Duration,
};

/// How this system's Tailscale handles files.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Platform {
    Linux,
    MacOs,
    Windows,
}

impl Platform {
    fn current() -> Platform {
        if cfg!(target_os = "macos") {
            Platform::MacOs
        } else if cfg!(windows) {
            Platform::Windows
        } else {
            Platform::Linux
        }
    }
}

#[derive(Default)]
struct Transfer {
    cancelled: bool,
    child: Option<Child>,
}

pub struct Cli {
    program: PathBuf,
    platform: Platform,
    transfer: Mutex<Transfer>,
}

impl Cli {
    /// Uses the Tailscale installed on this computer.
    pub fn detect() -> Cli {
        let platform = Platform::current();
        let path = env::var_os("PATH").unwrap_or_default();
        Cli::for_platform(find_program(&path, platform), platform)
    }

    pub fn new(program: PathBuf) -> Cli {
        Cli::for_platform(program, Platform::Linux)
    }

    pub fn for_platform(program: PathBuf, platform: Platform) -> Cli {
        Cli {
            program,
            platform,
            transfer: Mutex::default(),
        }
    }

    fn command(&self) -> Command {
        let mut command = Command::new(&self.program);
        if self.platform == Platform::MacOs {
            // The program inside the Mac app opens its window without this.
            command.env("TAILSCALE_BE_CLI", "1");
        }
        command
    }

    fn lock(&self) -> MutexGuard<'_, Transfer> {
        self.transfer.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Runs a transfer that `cancel` can stop. The lock is only held briefly,
    /// so `cancel` never waits for the transfer.
    fn run_transfer(&self, arguments: &[OsString], input: Stdio) -> Result<()> {
        let mut stderr = {
            let mut transfer = self.lock();
            ensure!(!transfer.cancelled, "Cancelled");
            let mut child = self
                .command()
                .args(arguments)
                .stdin(input)
                .stdout(Stdio::null())
                .stderr(Stdio::piped())
                .spawn()
                .map_err(cannot_start)?;
            let stderr = child.stderr.take().context("No error output")?;
            transfer.child = Some(child);
            stderr
        };
        let mut errors = Vec::new();
        stderr.read_to_end(&mut errors)?;
        let status = loop {
            let mut transfer = self.lock();
            let child = transfer.child.as_mut().context("No transfer")?;
            if let Some(status) = child.try_wait()? {
                transfer.child = None;
                ensure!(!transfer.cancelled, "Cancelled");
                break status;
            }
            drop(transfer);
            thread::sleep(Duration::from_millis(10));
        };
        if !status.success() {
            bail!(explain(&String::from_utf8_lossy(&errors)));
        }
        Ok(())
    }
}

fn find_program(path: &OsStr, platform: Platform) -> PathBuf {
    let (name, fallback) = match platform {
        Platform::Linux => ("tailscale", None),
        Platform::MacOs => (
            "tailscale",
            Some("/Applications/Tailscale.app/Contents/MacOS/Tailscale"),
        ),
        Platform::Windows => (
            "tailscale.exe",
            Some(r"C:\Program Files\Tailscale\tailscale.exe"),
        ),
    };
    env::split_paths(path)
        .filter(|dir| dir.is_absolute())
        .map(|dir| dir.join(name))
        .chain(fallback.map(PathBuf::from))
        .find(|program| program.is_file())
        .unwrap_or_else(|| name.into())
}

fn cannot_start(error: io::Error) -> anyhow::Error {
    if error.kind() == io::ErrorKind::NotFound {
        anyhow::anyhow!("Tailscale isn't installed. Get it from https://tailscale.com/download")
    } else {
        anyhow::anyhow!("Couldn't start Tailscale: {error}")
    }
}

/// Turns Tailscale's error output into something the user can act on.
pub fn explain(stderr: &str) -> String {
    let lower = stderr.to_lowercase();
    if lower.contains("access denied") {
        return "Permission needed. Run once: sudo tailscale set --operator=$USER".into();
    }
    if lower.contains("failed to connect to local") {
        return "Tailscale isn't running".into();
    }
    match stderr.lines().map(str::trim).rfind(|l| !l.is_empty()) {
        Some(line) => line.into(),
        None => "Tailscale failed without saying why".into(),
    }
}

fn count_entries(dir: &Path) -> usize {
    fs::read_dir(dir).map_or(0, |entries| entries.count())
}

impl Backend for Cli {
    fn network(&self) -> Result<Network> {
        let output = self
            .command()
            .args(["status", "--json"])
            .stdin(Stdio::null())
            .output()
            .map_err(cannot_start)?;
        if !output.status.success() {
            bail!(explain(&String::from_utf8_lossy(&output.stderr)));
        }
        parse_status(&String::from_utf8_lossy(&output.stdout))
    }

    fn send(&self, file: &Path, to: &Device) -> Result<()> {
        // A relative name starting with "-" would be read as an option.
        ensure!(file.is_absolute(), "{} isn't a full path", file.display());
        let mut arguments: Vec<OsString> = ["file", "cp", "--update-interval=0"]
            .map(OsString::from)
            .into();
        let input = if self.platform == Platform::MacOs {
            // The App Store version may not be allowed to open the file itself.
            let mut name = OsString::from("--name=");
            name.push(file.file_name().context("Not a file")?);
            arguments.extend([name, "-".into()]);
            File::open(file)?.into()
        } else {
            arguments.push(file.into());
            Stdio::null()
        };
        arguments.push(format!("{}:", to.address).into());
        self.run_transfer(&arguments, input)
    }

    fn receive(&self, into: &Path) -> Result<String> {
        match self.platform {
            Platform::Linux => {}
            Platform::MacOs => {
                return Ok("The Tailscale app saves files to Downloads by itself. \
                    If you use Homebrew's Tailscale, run: tailscale file get ~/Downloads"
                    .into());
            }
            Platform::Windows => {
                return Ok("Tailscale saves files to Downloads by itself".into());
            }
        }
        let before = count_entries(into);
        let mut arguments: Vec<OsString> = ["file", "get", "--conflict=rename"]
            .map(OsString::from)
            .into();
        arguments.push(into.into());
        self.run_transfer(&arguments, Stdio::null())?;
        Ok(match count_entries(into).saturating_sub(before) {
            0 => "No new files waiting".into(),
            1 => format!("Saved 1 file to {}", into.display()),
            n => format!("Saved {n} files to {}", into.display()),
        })
    }

    fn cancel(&self) {
        let mut transfer = self.lock();
        transfer.cancelled = true;
        if let Some(child) = &mut transfer.child {
            // It may have just finished, which is fine.
            let _ = child.kill();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn access_denied_is_explained() {
        assert!(explain("Access denied").contains("sudo tailscale set --operator=$USER"));
    }

    #[test]
    fn finds_the_program_on_the_path() {
        let dir = tempfile::tempdir().unwrap();
        let program = dir.path().join("tailscale.exe");
        std::fs::write(&program, "").unwrap();
        assert_eq!(
            find_program(dir.path().as_os_str(), Platform::Windows),
            program
        );
    }

    #[test]
    fn missing_program_is_explained() {
        let cli = Cli::new("/nowhere/tailscale".into());
        let error = cli.network().unwrap_err().to_string();
        assert!(error.contains("Tailscale isn't installed"), "{error}");
    }

    #[test]
    fn other_systems_deliver_files_themselves() {
        for platform in [Platform::MacOs, Platform::Windows] {
            let cli = Cli::for_platform("/nowhere/tailscale".into(), platform);
            let message = cli.receive(Path::new("/tmp")).unwrap();
            assert!(message.contains("Downloads"), "{message}");
            // Homebrew's Tailscale on a Mac keeps them until asked.
            assert_eq!(
                message.contains("tailscale file get"),
                platform == Platform::MacOs
            );
        }
    }

    /// These run a small shell script in place of `tailscale`.
    #[cfg(unix)]
    mod with_fake_program {
        use super::*;
        use std::{
            fs,
            os::unix::fs::PermissionsExt,
            sync::Arc,
            thread,
            time::{Duration, Instant},
        };
        use tempfile::TempDir;

        fn fake(script: &str) -> (TempDir, PathBuf) {
            let dir = tempfile::tempdir().unwrap();
            let program = dir.path().join("tailscale");
            // Written by a child process: another test forking while we held the
            // file open for writing would make running it fail with "text file busy".
            let status = std::process::Command::new("sh")
                .args([
                    "-c",
                    r#"printf '#!/bin/sh\n%s\n' "$1" > "$2""#,
                    "sh",
                    script,
                ])
                .arg(&program)
                .status()
                .unwrap();
            assert!(status.success());
            fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
            (dir, program)
        }

        fn recorder() -> (TempDir, PathBuf) {
            fake(r#"d=$(dirname "$0"); printf '%s\0' "$@" > "$d/args"; cat > "$d/stdin""#)
        }

        fn arguments(dir: &TempDir) -> Vec<String> {
            let text = fs::read_to_string(dir.path().join("args")).unwrap();
            text.split_terminator('\0').map(String::from).collect()
        }

        fn phone() -> Device {
            Device {
                id: "1".into(),
                name: "phone".into(),
                os: "android".into(),
                address: "100.64.0.2".into(),
                online: true,
                can_receive: true,
            }
        }

        #[test]
        fn send_passes_exact_arguments() {
            let (dir, program) = recorder();
            let file = Path::new("/abs/-my file.txt");
            Cli::new(program).send(file, &phone()).unwrap();
            assert_eq!(
                arguments(&dir),
                [
                    "file",
                    "cp",
                    "--update-interval=0",
                    "/abs/-my file.txt",
                    "100.64.0.2:"
                ]
            );
        }

        #[test]
        fn macos_sends_through_standard_input() {
            let (dir, program) = recorder();
            let file = dir.path().join("-my file.txt");
            fs::write(&file, "hello").unwrap();
            Cli::for_platform(program, Platform::MacOs)
                .send(&file, &phone())
                .unwrap();
            assert_eq!(
                arguments(&dir),
                [
                    "file",
                    "cp",
                    "--update-interval=0",
                    "--name=-my file.txt",
                    "-",
                    "100.64.0.2:"
                ]
            );
            assert_eq!(
                fs::read_to_string(dir.path().join("stdin")).unwrap(),
                "hello"
            );
        }

        #[test]
        fn relative_paths_are_refused() {
            let (dir, program) = recorder();
            assert!(Cli::new(program).send(Path::new("-x"), &phone()).is_err());
            assert!(!dir.path().join("args").exists());
        }

        #[test]
        fn receive_never_overwrites() {
            let (dir, program) = recorder();
            Cli::new(program).receive(Path::new("/downloads")).unwrap();
            assert_eq!(
                arguments(&dir),
                ["file", "get", "--conflict=rename", "/downloads"]
            );
        }

        #[test]
        fn failed_send_returns_stderr() {
            let (_dir, program) = fake("echo 'device is asleep' >&2; exit 1");
            let error = Cli::new(program)
                .send(Path::new("/a"), &phone())
                .unwrap_err()
                .to_string();
            assert!(error.contains("device is asleep"), "{error}");
        }

        #[test]
        fn long_output_does_not_block() {
            let (_dir, program) = fake("head -c 300000 /dev/zero | tr '\\0' x >&2; exit 1");
            assert!(Cli::new(program).send(Path::new("/a"), &phone()).is_err());
        }

        #[test]
        fn network_reads_status() {
            let (_dir, program) = fake(r#"echo '{"BackendState":"Stopped","Peer":null}'"#);
            assert_eq!(Cli::new(program).network().unwrap().state, "Stopped");
        }

        #[test]
        fn cancel_stops_a_running_send() {
            let (dir, program) = fake(r#"touch "$(dirname "$0")/started"; exec sleep 30"#);
            let cli = Arc::new(Cli::new(program));
            let worker = {
                let cli = cli.clone();
                thread::spawn(move || cli.send(Path::new("/a"), &phone()))
            };
            let started = Instant::now();
            while !dir.path().join("started").exists() {
                assert!(started.elapsed() < Duration::from_secs(5), "never started");
                thread::sleep(Duration::from_millis(5));
            }
            let cancelled = Instant::now();
            cli.cancel();
            assert!(worker.join().unwrap().is_err());
            assert!(cancelled.elapsed() < Duration::from_secs(2));
            assert!(cli.send(Path::new("/a"), &phone()).is_err());
        }
    }
}
