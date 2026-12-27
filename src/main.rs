use anyhow::{Context, Result};
use clap::Parser;
use ratatui::{
    DefaultTerminal,
    crossterm::event::{self, Event as Input, KeyEventKind},
};
use std::{
    env,
    path::PathBuf,
    sync::{Arc, mpsc},
    time::{Duration, Instant},
};
use taildeck::{
    app::{Action, App},
    backend::Backend,
    demo::Demo,
    files::Browser,
    tailscale::Cli,
    ui,
    worker::{self, Event},
};

const KEY_WAIT: Duration = Duration::from_millis(100);
const REFRESH_EVERY: Duration = Duration::from_secs(5);

/// Send and collect files over Tailscale, from your terminal.
#[derive(Parser)]
#[command(version)]
struct Options {
    /// Try the app with made-up devices. Nothing is really sent
    #[arg(long)]
    demo: bool,
    /// The folder to start in [default: your Downloads folder]
    #[arg(long, value_name = "PATH")]
    dir: Option<PathBuf>,
}

fn main() -> Result<()> {
    let options = Options::parse();
    let home = env::home_dir().context("Couldn't find your home folder")?;
    let downloads = Some(home.join("Downloads"))
        .filter(|dir| dir.is_dir())
        .unwrap_or(home);
    let start = options.dir.unwrap_or_else(|| downloads.clone());
    let browser = Browser::open(start.clone())
        .with_context(|| format!("Couldn't open {}", start.display()))?;
    let backend: Arc<dyn Backend> = if options.demo {
        Arc::new(Demo::new())
    } else {
        Arc::new(Cli::detect())
    };
    let mut app = App::new(browser, downloads);
    app.demo = options.demo;
    let result = ratatui::run(|terminal| run(terminal, app, &backend));
    // Also after an error, so no transfer outlives the app.
    backend.cancel();
    result
}

fn run(terminal: &mut DefaultTerminal, mut app: App, backend: &Arc<dyn Backend>) -> Result<()> {
    let (sender, events) = mpsc::channel();
    let start = |action| worker::run(backend.clone(), action, sender.clone());
    // One refresh at a time, so a slow Tailscale can't pile them up.
    let mut refreshing = true;
    let mut refreshed = Instant::now();
    start(Action::Refresh);
    loop {
        for event in events.try_iter() {
            if matches!(event, Event::Network(_)) {
                refreshing = false;
                refreshed = Instant::now();
            }
            app.event(event);
        }
        let mut refresh = refreshed.elapsed() >= REFRESH_EVERY;
        terminal.draw(|frame| ui::draw(frame, &app))?;
        // Windows also reports key releases, which must not count as presses.
        if event::poll(KEY_WAIT)?
            && let Input::Key(key) = event::read()?
            && key.kind != KeyEventKind::Release
        {
            match app.key(key) {
                Some(Action::Quit) => return Ok(()),
                Some(Action::Refresh) => refresh = true,
                Some(action) => start(action),
                None => {}
            }
        }
        if refresh && !refreshing {
            refreshing = true;
            start(Action::Refresh);
        }
    }
}
