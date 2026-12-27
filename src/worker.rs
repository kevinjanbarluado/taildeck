//! Runs slow work on a background thread so the screen never freezes.

use crate::{app::Action, backend::Backend, model::Network};
use std::{
    path::PathBuf,
    sync::{Arc, mpsc::Sender},
    thread,
};

#[derive(Debug, PartialEq, Eq)]
pub enum Event {
    Network(Result<Network, String>),
    Sent {
        file: PathBuf,
        to: String,
        result: Result<(), String>,
    },
    Received(Result<String, String>),
    /// A send or receive job ended. Refreshes don't report this.
    Finished,
}

pub fn run(backend: Arc<dyn Backend>, action: Action, events: Sender<Event>) {
    thread::spawn(move || {
        // Sending an event only fails once the app has quit.
        let report = |event| {
            let _ = events.send(event);
        };
        let text = |error: anyhow::Error| error.to_string();
        match action {
            Action::Refresh => report(Event::Network(backend.network().map_err(text))),
            Action::Send { files, to } => {
                for file in files {
                    let result = backend.send(&file, &to).map_err(text);
                    report(Event::Sent {
                        file,
                        to: to.name.clone(),
                        result,
                    });
                }
                report(Event::Finished);
            }
            Action::Receive { into } => {
                report(Event::Received(backend.receive(&into).map_err(text)));
                report(Event::Finished);
            }
            Action::Quit => {}
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Device;
    use anyhow::{Result, bail};
    use std::{path::Path, sync::mpsc};

    struct Picky;

    impl Backend for Picky {
        fn network(&self) -> Result<Network> {
            bail!("no network")
        }
        fn send(&self, file: &Path, _to: &Device) -> Result<()> {
            if file == Path::new("/bad") {
                bail!("device went offline")
            }
            Ok(())
        }
        fn receive(&self, _into: &Path) -> Result<String> {
            Ok("Got it".into())
        }
        fn cancel(&self) {}
    }

    fn events(action: Action) -> Vec<Event> {
        let (sender, receiver) = mpsc::channel();
        run(Arc::new(Picky), action, sender);
        receiver.iter().collect()
    }

    #[test]
    fn one_failed_file_does_not_stop_the_rest() {
        let to = Device {
            id: "1".into(),
            name: "phone".into(),
            os: "android".into(),
            address: "100.64.0.2".into(),
            online: true,
            can_receive: true,
        };
        let sent = |file: &str, result| Event::Sent {
            file: file.into(),
            to: "phone".into(),
            result,
        };
        assert_eq!(
            events(Action::Send {
                files: vec!["/bad".into(), "/good".into()],
                to,
            }),
            [
                sent("/bad", Err("device went offline".into())),
                sent("/good", Ok(())),
                Event::Finished,
            ]
        );
    }

    #[test]
    fn receive_reports_then_finishes() {
        assert_eq!(
            events(Action::Receive { into: "/d".into() }),
            [Event::Received(Ok("Got it".into())), Event::Finished]
        );
    }

    #[test]
    fn refresh_does_not_report_finished() {
        assert_eq!(
            events(Action::Refresh),
            [Event::Network(Err("no network".into()))]
        );
    }
}
