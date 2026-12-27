//! What the app knows, and how keys and finished work change it. It draws
//! nothing, and its only IO is listing folders.

use crate::{files::Browser, model::Device, worker::Event};
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use std::{io, mem, path::PathBuf};

/// Older messages are dropped beyond this.
const MAX_NOTICES: usize = 100;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    Refresh,
    Send { files: Vec<PathBuf>, to: Device },
    Receive { into: PathBuf },
    Quit,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pane {
    Devices,
    Files,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Info,
    Good,
    Bad,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notice {
    pub kind: Kind,
    pub text: String,
}

pub struct App {
    pub browser: Browser,
    pub devices: Vec<Device>,
    pub pane: Pane,
    pub searching: bool,
    /// Nothing is really sent, and the screen has to say so.
    pub demo: bool,
    /// What the running job is doing, if there is one.
    pub busy: Option<String>,
    /// Everything we told the user, newest last.
    pub notices: Vec<Notice>,
    downloads: PathBuf,
    /// Remembered by id, so a refresh can't move it to another device.
    selected_id: Option<String>,
    /// Tailscale's own word for its state. `None` before the first answer.
    state: Option<String>,
    network_error: Option<String>,
    quit_armed: bool,
    /// Files sent and failed so far in the running job.
    sent: usize,
    failed: usize,
}

impl App {
    pub fn new(browser: Browser, downloads: PathBuf) -> App {
        App {
            browser,
            devices: Vec::new(),
            pane: Pane::Files,
            searching: false,
            demo: false,
            busy: None,
            notices: Vec::new(),
            downloads,
            selected_id: None,
            state: None,
            network_error: None,
            quit_armed: false,
            sent: 0,
            failed: 0,
        }
    }

    /// The selected device's place in `devices`.
    pub fn selected(&self) -> Option<usize> {
        let id = self.selected_id.as_ref()?;
        self.devices.iter().position(|d| d.id == *id)
    }

    /// A few words on the connection, for the title bar.
    pub fn status(&self) -> &str {
        match self.state.as_deref() {
            None if self.network_error.is_none() => "connecting",
            Some("Running") => "connected",
            Some("Stopped") => "Tailscale is off",
            Some("NeedsLogin") => "signed out of Tailscale",
            Some("Starting") => "Tailscale is starting",
            _ => "not connected",
        }
    }

    pub fn key(&mut self, key: KeyEvent) -> Option<Action> {
        let quit_armed = mem::take(&mut self.quit_armed);
        if key.modifiers.contains(KeyModifiers::CONTROL) {
            return match key.code {
                KeyCode::Char('c') => self.quit(quit_armed),
                _ => None,
            };
        }
        if self.searching {
            self.search_key(key.code);
            return None;
        }
        match key.code {
            KeyCode::Char('q') => return self.quit(quit_armed),
            KeyCode::Char('s') => return self.send(),
            KeyCode::Char('g') => return self.receive(),
            KeyCode::Char('r') => {
                let result = self.browser.reload();
                self.check_folder(result);
                return Some(Action::Refresh);
            }
            KeyCode::Char('.') => {
                let show = !self.browser.show_hidden();
                let result = self.browser.set_show_hidden(show);
                self.check_folder(result);
                let text = if show {
                    "Showing hidden files"
                } else {
                    "Not showing hidden files"
                };
                self.tell(Kind::Info, text);
            }
            KeyCode::Char('/') => {
                self.pane = Pane::Files;
                self.searching = true;
            }
            KeyCode::Tab | KeyCode::BackTab => {
                self.pane = match self.pane {
                    Pane::Devices => Pane::Files,
                    Pane::Files => Pane::Devices,
                }
            }
            KeyCode::Down | KeyCode::Char('j') => self.move_by(1),
            KeyCode::Up | KeyCode::Char('k') => self.move_by(-1),
            KeyCode::PageDown => self.move_by(10),
            KeyCode::PageUp => self.move_by(-10),
            KeyCode::Esc => self.browser.set_query(String::new()),
            code if self.pane == Pane::Files => match code {
                KeyCode::Char(' ') => self.browser.toggle(),
                KeyCode::Enter => {
                    let result = self.browser.enter();
                    self.check_folder(result);
                }
                KeyCode::Backspace => {
                    let result = self.browser.up();
                    self.check_folder(result);
                }
                _ => {}
            },
            _ => {}
        }
        None
    }

    fn search_key(&mut self, code: KeyCode) {
        let mut query = self.browser.query.clone();
        match code {
            KeyCode::Char(c) => query.push(c),
            KeyCode::Backspace => {
                query.pop();
            }
            KeyCode::Esc => {
                query.clear();
                self.searching = false;
            }
            KeyCode::Enter => {
                self.searching = false;
                return;
            }
            KeyCode::Down => return self.browser.move_cursor(1),
            KeyCode::Up => return self.browser.move_cursor(-1),
            _ => return,
        }
        self.browser.set_query(query);
    }

    pub fn event(&mut self, event: Event) {
        match event {
            Event::Network(Ok(network)) => {
                self.network_error = None;
                self.state = Some(network.state);
                self.devices = network.devices;
                if self.selected_id.is_none() {
                    self.selected_id = self.devices.first().map(|d| d.id.clone());
                }
            }
            Event::Network(Err(error)) => {
                self.state = None;
                self.devices.clear();
                // This is checked every few seconds, so only say it once.
                if self.network_error.as_ref() != Some(&error) {
                    self.tell(Kind::Bad, error.clone());
                    self.network_error = Some(error);
                }
            }
            Event::Sent { file, to, result } => {
                let name = file.file_name().unwrap_or_default().to_string_lossy();
                match result {
                    Ok(()) => {
                        self.sent += 1;
                        self.browser.untick(&file);
                        if self.demo {
                            let text = format!("{name} → {to} (demo, not really sent)");
                            return self.tell(Kind::Info, text);
                        }
                        self.tell(Kind::Good, format!("{name} → {to}"));
                    }
                    Err(error) => {
                        self.failed += 1;
                        self.tell(Kind::Bad, format!("{name} → {to}: {error}"));
                    }
                }
            }
            Event::Received(result) => {
                let reloaded = self.browser.reload();
                self.check_folder(reloaded);
                match result {
                    Ok(message) => self.tell(Kind::Good, message),
                    Err(error) => self.tell(Kind::Bad, error),
                }
            }
            Event::Finished => {
                self.busy = None;
                self.sum_up();
            }
        }
    }

    /// Says how a job of several files went, since a failure may have
    /// scrolled out of view.
    fn sum_up(&mut self) {
        let (sent, failed) = (mem::take(&mut self.sent), mem::take(&mut self.failed));
        if self.demo || sent + failed < 2 {
            return;
        }
        if failed == 0 {
            self.tell(Kind::Good, format!("{sent} sent"));
        } else {
            let text = format!("{sent} sent, {failed} failed (still ticked)");
            self.tell(Kind::Bad, text);
        }
    }

    fn tell(&mut self, kind: Kind, text: impl Into<String>) {
        self.notices.push(Notice {
            kind,
            text: text.into(),
        });
        if self.notices.len() > MAX_NOTICES {
            self.notices.remove(0);
        }
    }

    fn check_folder(&mut self, result: io::Result<()>) {
        if let Err(error) = result {
            self.tell(Kind::Bad, format!("Can't open that folder: {error}"));
        }
    }

    fn move_by(&mut self, by: isize) {
        if self.pane == Pane::Files {
            return self.browser.move_cursor(by);
        }
        let last = self.devices.len().saturating_sub(1);
        let place = match self.selected() {
            Some(place) => place.saturating_add_signed(by).min(last),
            None => 0,
        };
        if let Some(device) = self.devices.get(place) {
            self.selected_id = Some(device.id.clone());
        }
    }

    fn quit(&mut self, armed: bool) -> Option<Action> {
        if self.busy.is_none() || armed {
            return Some(Action::Quit);
        }
        self.quit_armed = true;
        self.tell(
            Kind::Info,
            "Still working. Press q again to stop it and quit",
        );
        None
    }

    fn is_busy(&mut self) -> bool {
        if self.busy.is_some() {
            self.tell(Kind::Info, "Wait for the current job to finish");
        }
        self.busy.is_some()
    }

    fn send(&mut self) -> Option<Action> {
        if self.is_busy() {
            return None;
        }
        let files = self.browser.ticked();
        if files.is_empty() {
            self.tell(Kind::Info, "Tick a file first (Space)");
            return None;
        }
        if self.state.as_deref() != Some("Running") {
            let status = self.status().to_string();
            self.tell(Kind::Bad, format!("Can't send: {status}"));
            return None;
        }
        let Some(to) = self.selected().map(|place| self.devices[place].clone()) else {
            self.tell(Kind::Info, "Pick a device first (Tab)");
            return None;
        };
        if !to.can_receive {
            let text = format!("{} can't receive files right now", to.name);
            self.tell(Kind::Bad, text);
            return None;
        }
        self.busy = Some(match files.len() {
            1 => format!("Sending 1 file to {}", to.name),
            n => format!("Sending {n} files to {}", to.name),
        });
        Some(Action::Send { files, to })
    }

    fn receive(&mut self) -> Option<Action> {
        if self.is_busy() {
            return None;
        }
        self.busy = Some("Checking for received files".into());
        Some(Action::Receive {
            into: self.downloads.clone(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Network;
    use ratatui::crossterm::event::{KeyCode, KeyModifiers};
    use std::fs;
    use tempfile::TempDir;

    fn device(name: &str, online: bool) -> Device {
        Device {
            id: format!("id-{name}"),
            name: name.into(),
            os: "linux".into(),
            address: "100.64.0.2".into(),
            online,
            can_receive: online,
        }
    }

    fn network(devices: &[Device]) -> Event {
        Event::Network(Ok(Network {
            state: "Running".into(),
            devices: devices.to_vec(),
        }))
    }

    fn app() -> (TempDir, App) {
        let dir = tempfile::tempdir().unwrap();
        for name in ["a.txt", "b.txt", "q.txt"] {
            fs::write(dir.path().join(name), "").unwrap();
        }
        let browser = Browser::open(dir.path().to_path_buf()).unwrap();
        let mut app = App::new(browser, dir.path().join("downloads"));
        app.event(network(&[device("laptop", true), device("phone", false)]));
        (dir, app)
    }

    fn press(app: &mut App, keys: &str) -> Option<Action> {
        let mut action = None;
        for key in keys.chars() {
            action = code(app, KeyCode::Char(key));
        }
        action
    }

    fn code(app: &mut App, code: KeyCode) -> Option<Action> {
        app.key(KeyEvent::new(code, KeyModifiers::NONE))
    }

    fn last(app: &App) -> &str {
        app.notices.last().map_or("", |n| &n.text)
    }

    #[test]
    fn send_needs_a_file() {
        let (_dir, mut app) = app();
        assert_eq!(press(&mut app, "s"), None);
        assert_eq!(last(&app), "Tick a file first (Space)");
    }

    #[test]
    fn send_refuses_offline_device() {
        let (_dir, mut app) = app();
        press(&mut app, " ");
        code(&mut app, KeyCode::Tab);
        assert_eq!(press(&mut app, "js"), None);
        assert_eq!(last(&app), "phone can't receive files right now");
    }

    #[test]
    fn send_refuses_when_tailscale_is_off() {
        let (_dir, mut app) = app();
        press(&mut app, " ");
        app.event(Event::Network(Ok(Network {
            state: "Stopped".into(),
            devices: vec![device("laptop", true)],
        })));
        assert_eq!(press(&mut app, "s"), None);
        assert_eq!(app.status(), "Tailscale is off");
    }

    #[test]
    fn send_returns_ticked_files() {
        let (dir, mut app) = app();
        assert_eq!(
            press(&mut app, " j s"),
            Some(Action::Send {
                files: vec![dir.path().join("a.txt"), dir.path().join("b.txt")],
                to: device("laptop", true),
            })
        );
        assert!(app.busy.is_some());
    }

    #[test]
    fn get_uses_the_downloads_folder() {
        let (dir, mut app) = app();
        assert_eq!(
            press(&mut app, "g"),
            Some(Action::Receive {
                into: dir.path().join("downloads")
            })
        );
    }

    #[test]
    fn second_job_is_refused_while_busy() {
        let (_dir, mut app) = app();
        assert!(press(&mut app, " s").is_some());
        assert_eq!(press(&mut app, "s"), None);
        assert_eq!(press(&mut app, "g"), None);
        app.event(Event::Finished);
        assert!(press(&mut app, "g").is_some());
    }

    #[test]
    fn quit_when_idle_is_immediate() {
        let (_dir, mut app) = app();
        assert_eq!(press(&mut app, "q"), Some(Action::Quit));
    }

    #[test]
    fn quit_while_busy_needs_two_presses() {
        let (_dir, mut app) = app();
        press(&mut app, "g");
        assert_eq!(press(&mut app, "q"), None);
        assert_eq!(press(&mut app, "jq"), None);
        assert_eq!(press(&mut app, "q"), Some(Action::Quit));
    }

    #[test]
    fn typing_q_in_search_does_not_quit() {
        let (_dir, mut app) = app();
        assert_eq!(press(&mut app, "/q"), None);
        assert_eq!(app.browser.visible().len(), 1);
        code(&mut app, KeyCode::Enter);
        assert!(!app.searching);
        assert_eq!(app.browser.query, "q");
        press(&mut app, "/");
        code(&mut app, KeyCode::Esc);
        assert_eq!(app.browser.query, "");
        assert_eq!(app.browser.visible().len(), 3);
    }

    #[test]
    fn control_c_quits_even_in_search() {
        let (_dir, mut app) = app();
        press(&mut app, "/");
        let key = KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL);
        assert_eq!(app.key(key), Some(Action::Quit));
    }

    #[test]
    fn refresh_keeps_selected_device() {
        let (_dir, mut app) = app();
        code(&mut app, KeyCode::Tab);
        press(&mut app, "j");
        app.event(network(&[
            device("a-new-one", true),
            device("phone", true),
            device("laptop", true),
        ]));
        assert_eq!(app.selected(), Some(1));
    }

    #[test]
    fn vanished_device_is_not_swapped_for_another() {
        let (_dir, mut app) = app();
        press(&mut app, " ");
        app.event(network(&[device("tablet", true)]));
        assert_eq!(app.selected(), None);
        assert_eq!(press(&mut app, "s"), None);
        assert_eq!(last(&app), "Pick a device first (Tab)");
        code(&mut app, KeyCode::Tab);
        press(&mut app, "j");
        assert_eq!(app.selected(), Some(0));
    }

    #[test]
    fn finished_clears_only_sent_ticks() {
        let (dir, mut app) = app();
        press(&mut app, " j s");
        for (name, result) in [("a.txt", Ok(())), ("b.txt", Err("offline".to_string()))] {
            app.event(Event::Sent {
                file: dir.path().join(name),
                to: "laptop".into(),
                result,
            });
        }
        app.event(Event::Finished);
        assert_eq!(app.browser.ticked(), [dir.path().join("b.txt")]);
        let texts: Vec<_> = app.notices.iter().map(|n| n.text.as_str()).collect();
        assert!(texts.ends_with(&[
            "a.txt → laptop",
            "b.txt → laptop: offline",
            "1 sent, 1 failed (still ticked)"
        ]));
        assert_eq!(app.notices.last().unwrap().kind, Kind::Bad);
    }

    #[test]
    fn repeated_network_errors_are_told_once() {
        let (_dir, mut app) = app();
        let before = app.notices.len();
        for _ in 0..3 {
            app.event(Event::Network(Err("not running".into())));
        }
        assert_eq!(app.notices.len(), before + 1);
        assert_eq!(app.status(), "not connected");
    }

    #[test]
    fn unreadable_folder_is_a_message() {
        let (dir, mut app) = app();
        fs::create_dir(dir.path().join("gone")).unwrap();
        press(&mut app, "r");
        app.browser.cursor = 0;
        fs::remove_dir(dir.path().join("gone")).unwrap();
        code(&mut app, KeyCode::Enter);
        assert_eq!(app.notices.last().unwrap().kind, Kind::Bad);
    }

    #[test]
    fn received_files_show_up() {
        let (dir, mut app) = app();
        fs::write(dir.path().join("new.txt"), "").unwrap();
        app.event(Event::Received(Ok("Saved".into())));
        assert_eq!(app.browser.visible().len(), 4);
        assert_eq!(last(&app), "Saved");
    }

    #[test]
    fn demo_never_claims_a_file_was_sent() {
        let (_dir, mut app) = app();
        app.demo = true;
        app.event(Event::Sent {
            file: "/x/a.txt".into(),
            to: "phone".into(),
            result: Ok(()),
        });
        assert_eq!(last(&app), "a.txt → phone (demo, not really sent)");
        assert_eq!(app.notices.last().unwrap().kind, Kind::Info);
    }

    #[test]
    fn dot_shows_and_hides_hidden_files() {
        let (dir, mut app) = app();
        fs::write(dir.path().join(".secret"), "").unwrap();
        press(&mut app, ".");
        assert_eq!(app.browser.visible().len(), 4);
        assert_eq!(last(&app), "Showing hidden files");
        press(&mut app, ".");
        assert_eq!(app.browser.visible().len(), 3);
        assert_eq!(last(&app), "Not showing hidden files");
        press(&mut app, "/.t");
        assert_eq!(app.browser.query, ".t");
    }

    #[test]
    fn several_sent_files_are_summed_up_per_job() {
        let (dir, mut app) = app();
        for _ in 0..2 {
            press(&mut app, "s");
            for name in ["a.txt", "b.txt"] {
                app.event(Event::Sent {
                    file: dir.path().join(name),
                    to: "laptop".into(),
                    result: Ok(()),
                });
            }
            app.event(Event::Finished);
            assert_eq!(last(&app), "2 sent");
        }
        assert_eq!(app.notices.last().unwrap().kind, Kind::Good);
    }
}
