//! Draws the app. Reads the state and never changes it.

use crate::{
    app::{App, Kind, Notice, Pane},
    model::display_safe,
};
use ratatui::{
    Frame,
    layout::{Constraint, Layout, Rect},
    style::{Color, Modifier, Style, Stylize},
    text::{Line, Span},
    widgets::{Block, BorderType, List, ListItem, ListState, Paragraph},
};

use std::{env, mem, path::Path};

const ACCENT: Color = Color::Cyan;
/// How many recent messages fit in the bottom panel.
const NOTICE_ROWS: u16 = 4;

pub fn draw(frame: &mut Frame, app: &App) {
    let [title, body, activity, keys] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Min(3),
        Constraint::Length(NOTICE_ROWS + 2),
        Constraint::Length(1),
    ])
    .areas(frame.area());
    let [devices, files] =
        Layout::horizontal([Constraint::Percentage(38), Constraint::Percentage(62)]).areas(body);
    draw_title(frame, title, app);
    draw_devices(frame, devices, app);
    draw_files(frame, files, app);
    draw_activity(frame, activity, app);
    draw_keys(frame, keys, app);
}

fn panel(title: String, focused: bool) -> Block<'static> {
    let border = if focused {
        Style::new().fg(ACCENT)
    } else {
        Style::new().fg(Color::DarkGray)
    };
    let mut title = Span::from(format!(" {title} ")).gray();
    if focused {
        title = title.fg(ACCENT).bold();
    }
    Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(border)
        .title(title)
}

fn highlight(focused: bool) -> Style {
    if focused {
        Style::new().bg(Color::Indexed(238)).bold()
    } else {
        Style::new().add_modifier(Modifier::BOLD)
    }
}

fn draw_title(frame: &mut Frame, area: Rect, app: &App) {
    if app.demo {
        let label = " DEMO: nothing is really sent ".black().on_yellow().bold();
        frame.render_widget(Line::from(label).centered(), area);
    }
    let status = app.status();
    let (symbol, color) = if status == "connected" {
        ("●", Color::Green)
    } else {
        ("○", Color::Yellow)
    };
    frame.render_widget(
        Line::from(" TailDeck".bold().fg(ACCENT)).left_aligned(),
        area,
    );
    frame.render_widget(
        Line::from(format!("{symbol} {status} ").fg(color)).right_aligned(),
        area,
    );
}

fn draw_devices(frame: &mut Frame, area: Rect, app: &App) {
    let focused = app.pane == Pane::Devices;
    let block = panel("Devices".into(), focused);
    if app.devices.is_empty() {
        let hint = Paragraph::new("No devices to show").gray();
        return frame.render_widget(hint.block(block), area);
    }
    let rows = app.devices.iter().map(|device| {
        let name = display_safe(&device.name);
        let mut row = if device.online {
            vec!["● ".green(), name.into()]
        } else {
            vec!["○ ".gray(), name.gray()]
        };
        row.push(format!("  {}", display_safe(&device.os)).gray());
        if device.online && !device.can_receive {
            row.push("  no file sharing".yellow());
        }
        ListItem::new(Line::from(row))
    });
    let mut block = block;
    if let Some(device) = app.selected().map(|place| &app.devices[place]) {
        block = block.title_bottom(format!(" {} ", display_safe(&device.address)).gray());
    }
    let list = List::new(rows)
        .block(block)
        .highlight_symbol("› ")
        .highlight_style(highlight(focused));
    let mut state = ListState::default().with_selected(app.selected());
    frame.render_stateful_widget(list, area, &mut state);
}

fn draw_files(frame: &mut Frame, area: Rect, app: &App) {
    let focused = app.pane == Pane::Files;
    let browser = &app.browser;
    let entries = browser.visible();
    let dir = short_path(&browser.dir, env::home_dir().as_deref());
    let mut block = panel(display_safe(&dir), focused);
    if app.searching || !browser.query.is_empty() {
        let end = if app.searching { "▏" } else { "" };
        let query = format!(" /{}{end} ", display_safe(&browser.query));
        block = block.title_bottom(query.yellow());
    }
    let ticked = browser.ticked().len();
    if ticked > 0 {
        block =
            block.title_bottom(Line::from(format!(" {ticked} ticked ").green()).right_aligned());
    }
    if entries.is_empty() {
        let hint = if browser.query.is_empty() {
            "Nothing here"
        } else {
            "No matches"
        };
        return frame.render_widget(Paragraph::new(hint).gray().block(block), area);
    }
    let rows = entries.iter().map(|entry| {
        let name = display_safe(&entry.name);
        ListItem::new(Line::from(if entry.is_dir {
            vec!["    ".into(), format!("{name}/").blue()]
        } else if browser.is_ticked(&entry.path) {
            vec![
                "[x] ".green(),
                name.green(),
                format!("  {}", size(entry.size)).gray(),
            ]
        } else {
            vec![
                "[ ] ".gray(),
                name.into(),
                format!("  {}", size(entry.size)).gray(),
            ]
        }))
    });
    let list = List::new(rows)
        .block(block)
        .highlight_symbol("› ")
        .highlight_style(highlight(focused));
    let mut state = ListState::default().with_selected(Some(browser.cursor));
    frame.render_stateful_widget(list, area, &mut state);
}

fn draw_activity(frame: &mut Frame, area: Rect, app: &App) {
    let busy = app
        .busy
        .iter()
        .map(|text| Line::from(format!("… {}", display_safe(text)).yellow()));
    let room = usize::from(NOTICE_ROWS) - app.busy.iter().len();
    let width = usize::from(area.width.saturating_sub(2));
    let recent = app.notices.len().saturating_sub(room);
    let told: Vec<Line> = app.notices[recent..]
        .iter()
        .flat_map(|notice| notice_lines(notice, width))
        .collect();
    let first = told.len().saturating_sub(room);
    let lines: Vec<Line> = told.into_iter().skip(first).chain(busy).collect();
    let block = panel("Activity".into(), false);
    frame.render_widget(Paragraph::new(lines).block(block), area);
}

/// Splits text into lines that fit, at spaces where possible.
fn wrap(text: &str, width: usize) -> Vec<String> {
    let columns = |text: &str| Span::raw(text).width();
    let mut lines = vec![String::new()];
    for word in text.split_inclusive(' ') {
        let mut line = lines.pop().unwrap_or_default();
        if !line.is_empty() && columns(&line) + columns(word.trim_end()) > width {
            lines.push(mem::take(&mut line));
        }
        for c in word.chars() {
            let c = c.to_string();
            if c != " " && !line.is_empty() && columns(&line) + columns(&c) > width {
                lines.push(mem::take(&mut line));
            }
            line += &c;
        }
        lines.push(line);
    }
    lines.iter().map(|line| line.trim_end().into()).collect()
}

fn notice_lines(notice: &Notice, width: usize) -> Vec<Line<'static>> {
    let (symbol, style) = match notice.kind {
        Kind::Info => ("·", Style::new()),
        Kind::Good => ("✓", Style::new().green()),
        Kind::Bad => ("✗", Style::new().red()),
    };
    wrap(&display_safe(&notice.text), width.saturating_sub(2))
        .into_iter()
        .enumerate()
        .map(|(n, text)| {
            let start = if n == 0 { symbol } else { " " };
            Line::styled(format!("{start} {text}"), style)
        })
        .collect()
}

fn draw_keys(frame: &mut Frame, area: Rect, app: &App) {
    let keys: &[(&str, &str)] = if app.searching {
        &[("type", "to search"), ("Enter", "keep"), ("Esc", "clear")]
    } else {
        &[
            ("Space", "tick"),
            ("s", "send"),
            ("g", "get"),
            ("/", "search"),
            (".", "hidden"),
            ("Tab", "switch"),
            ("q", "quit"),
            ("Enter", "open"),
            ("Bksp", "up"),
        ]
    };
    let spans = keys.iter().flat_map(|(key, does)| {
        [
            format!(" {key}").fg(ACCENT).bold(),
            format!(" {does} ").gray(),
        ]
    });
    frame.render_widget(Line::from_iter(spans), area);
}

/// Writes the home folder as `~`.
fn short_path(dir: &Path, home: Option<&Path>) -> String {
    match home.and_then(|home| dir.strip_prefix(home).ok()) {
        Some(rest) if rest.as_os_str().is_empty() => "~".into(),
        Some(rest) => format!("~{}{}", std::path::MAIN_SEPARATOR, rest.display()),
        None => dir.to_string_lossy().into_owned(),
    }
}

fn size(bytes: u64) -> String {
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    let mut value = bytes as f64;
    let mut unit = "B";
    for next in ["KB", "MB", "GB", "TB"] {
        if value < 1024.0 {
            break;
        }
        value /= 1024.0;
        unit = next;
    }
    format!("{value:.1} {unit}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        files::Browser,
        model::{Device, Network},
        worker::Event,
    };
    use ratatui::{
        Terminal,
        backend::TestBackend,
        crossterm::event::{KeyCode, KeyEvent, KeyModifiers},
    };
    use std::fs;
    use tempfile::TempDir;

    fn app(files: &[&str], devices: &[(&str, bool)]) -> (TempDir, App) {
        let dir = tempfile::tempdir().unwrap();
        for name in files {
            fs::write(dir.path().join(name), vec![0; 2048]).unwrap();
        }
        let browser = Browser::open(dir.path().to_path_buf()).unwrap();
        let mut app = App::new(browser, dir.path().to_path_buf());
        app.event(Event::Network(Ok(Network {
            state: "Running".into(),
            devices: devices
                .iter()
                .map(|(name, online)| Device {
                    id: name.to_string(),
                    name: name.to_string(),
                    os: "linux".into(),
                    address: "100.64.0.2".into(),
                    online: *online,
                    can_receive: *online,
                })
                .collect(),
        })));
        (dir, app)
    }

    fn screen(app: &App, width: u16, height: u16) -> String {
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        terminal.draw(|frame| draw(frame, app)).unwrap();
        let buffer = terminal.backend().buffer();
        buffer
            .content
            .chunks(width as usize)
            .map(|row| row.iter().map(|c| c.symbol()).collect::<String>() + "\n")
            .collect()
    }

    fn press(app: &mut App, keys: &str) {
        for key in keys.chars() {
            app.key(KeyEvent::new(KeyCode::Char(key), KeyModifiers::NONE));
        }
    }

    #[test]
    fn shows_devices_files_and_keys() {
        let (_dir, mut app) = app(&["photo.jpg"], &[("laptop", true), ("server", false)]);
        press(&mut app, " ");
        let screen = screen(&app, 80, 24);
        for text in [
            "TailDeck",
            "connected",
            "● laptop",
            "○ server",
            "[x] photo.jpg",
            "2.0 KB",
            "s send",
            "g get",
            ". hidden",
            "q quit",
        ] {
            assert!(screen.contains(text), "no {text:?} in\n{screen}");
        }
    }

    #[test]
    fn tiny_terminal_does_not_panic() {
        let (_dir, app) = app(&["photo.jpg"], &[("laptop", true)]);
        for (width, height) in [(1, 1), (20, 5), (200, 2), (3, 60)] {
            screen(&app, width, height);
        }
    }

    #[test]
    fn empty_lists_show_hints() {
        let (_dir, mut app) = app(&[], &[]);
        let empty = screen(&app, 80, 24);
        assert!(empty.contains("No devices"), "{empty}");
        assert!(empty.contains("Nothing here"), "{empty}");
        press(&mut app, "/zzz");
        let searched = screen(&app, 80, 24);
        assert!(searched.contains("No matches"), "{searched}");
        assert!(searched.contains("/zzz"), "{searched}");
    }

    #[test]
    fn control_characters_are_not_drawn() {
        let (_dir, mut app) = app(&[], &[("evil\u{1b}[31mname", true)]);
        press(&mut app, "s");
        let screen = screen(&app, 80, 24);
        assert!(screen.contains("evil�[31mname"), "{screen}");
        assert!(!screen.contains('\u{1b}'));
    }

    #[test]
    fn latest_results_are_shown() {
        let (dir, mut app) = app(&["a.txt"], &[("laptop", true)]);
        press(&mut app, " s");
        assert!(screen(&app, 80, 24).contains("Sending 1 file to laptop"));
        app.event(Event::Sent {
            file: dir.path().join("a.txt"),
            to: "laptop".into(),
            result: Ok(()),
        });
        app.event(Event::Finished);
        let screen = screen(&app, 80, 24);
        assert!(screen.contains("✓ a.txt → laptop"), "{screen}");
        assert!(!screen.contains("Sending"), "{screen}");
    }

    #[test]
    fn cursor_is_scrolled_into_view() {
        let names: Vec<String> = (10..90).map(|n| format!("file-{n}.txt")).collect();
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        let (_dir, mut app) = app(&names, &[]);
        app.browser.move_cursor(79);
        assert!(screen(&app, 80, 24).contains("file-89.txt"));
    }

    #[test]
    fn sizes_are_readable() {
        assert_eq!(size(0), "0 B");
        assert_eq!(size(1023), "1023 B");
        assert_eq!(size(1536), "1.5 KB");
        assert_eq!(size(5 * 1024 * 1024), "5.0 MB");
        assert_eq!(size(u64::MAX), "16777216.0 TB");
    }

    #[test]
    fn demo_is_labelled() {
        let (_dir, mut app) = app(&[], &[]);
        let label = "DEMO: nothing is really sent";
        assert!(!screen(&app, 80, 24).contains(label));
        app.demo = true;
        assert!(screen(&app, 80, 24).contains(label));
    }

    #[test]
    fn text_is_never_dark_gray() {
        // Many themes make it almost the same colour as the background.
        let (_dir, app) = app(&["a.txt"], &[("laptop", true), ("server", false)]);
        let mut terminal = Terminal::new(TestBackend::new(80, 24)).unwrap();
        terminal.draw(|frame| draw(frame, &app)).unwrap();
        for cell in &terminal.backend().buffer().content {
            let text = cell.symbol().chars().all(|c| c.is_ascii_graphic());
            assert!(!text || cell.fg != Color::DarkGray, "{}", cell.symbol());
        }
    }

    #[test]
    fn home_is_shortened() {
        let home = Path::new("/home/sam");
        let shorten = |dir: &str| short_path(Path::new(dir), Some(home));
        assert_eq!(shorten("/home/sam"), "~");
        assert_eq!(
            shorten("/home/sam/Downloads"),
            format!("~{}Downloads", std::path::MAIN_SEPARATOR)
        );
        assert_eq!(shorten("/home/samuel"), "/home/samuel");
        assert_eq!(short_path(Path::new("/etc"), None), "/etc");
    }

    #[test]
    fn long_errors_are_shown_in_full() {
        let (dir, mut app) = app(&["holiday-photo.jpg"], &[("laptop", true)]);
        press(&mut app, " s");
        app.event(Event::Sent {
            file: dir.path().join("holiday-photo.jpg"),
            to: "laptop".into(),
            result: Err("Permission needed. Run once: sudo tailscale set --operator=$USER".into()),
        });
        app.event(Event::Finished);
        let screen = screen(&app, 80, 24);
        assert!(screen.contains("✗ holiday-photo.jpg"), "{screen}");
        assert!(screen.contains("--operator=$USER"), "{screen}");
    }

    #[test]
    fn wrapping_keeps_every_word() {
        assert_eq!(wrap("one two three", 8), ["one two", "three"]);
        assert_eq!(wrap("abcdefghij", 4), ["abcd", "efgh", "ij"]);
        assert_eq!(wrap("日本語", 4), ["日本", "語"]);
        assert_eq!(wrap("", 4), [""]);
        // No room at all must not loop forever.
        assert_eq!(wrap("ab", 0), ["a", "b"]);
    }
}
