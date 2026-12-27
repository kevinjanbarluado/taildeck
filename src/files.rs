//! The local file list: browsing, searching and ticking.

use std::{
    collections::BTreeSet,
    fs, io,
    path::{Path, PathBuf},
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub path: PathBuf,
    pub name: String,
    pub is_dir: bool,
    pub size: u64,
}

/// Folders first, then files, by name. Leaves out special files such as
/// pipes, anything that can't be read and, unless asked, hidden files.
pub fn list(dir: &Path, show_hidden: bool) -> io::Result<Vec<Entry>> {
    let mut entries: Vec<Entry> = fs::read_dir(dir)?
        .flatten()
        .filter_map(|entry| {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            let info = fs::metadata(&path).ok()?;
            let wanted =
                (show_hidden || !name.starts_with('.')) && (info.is_dir() || info.is_file());
            wanted.then(|| Entry {
                path,
                name,
                is_dir: info.is_dir(),
                size: info.len(),
            })
        })
        .collect();
    entries.sort_by_cached_key(|e| (!e.is_dir, e.name.to_lowercase(), e.name.clone()));
    Ok(entries)
}

#[derive(Debug)]
pub struct Browser {
    pub dir: PathBuf,
    pub query: String,
    pub cursor: usize,
    entries: Vec<Entry>,
    ticks: BTreeSet<PathBuf>,
    show_hidden: bool,
}

impl Browser {
    pub fn open(dir: PathBuf) -> io::Result<Browser> {
        let dir = std::path::absolute(dir)?;
        Ok(Browser {
            entries: list(&dir, false)?,
            dir,
            query: String::new(),
            cursor: 0,
            ticks: BTreeSet::new(),
            show_hidden: false,
        })
    }

    /// The entries that match the search.
    pub fn visible(&self) -> Vec<&Entry> {
        let query = self.query.to_lowercase();
        self.entries
            .iter()
            .filter(|e| e.name.to_lowercase().contains(&query))
            .collect()
    }

    pub fn is_ticked(&self, path: &Path) -> bool {
        self.ticks.contains(path)
    }

    pub fn ticked(&self) -> Vec<PathBuf> {
        self.ticks.iter().cloned().collect()
    }

    fn current(&self) -> Option<Entry> {
        self.visible().get(self.cursor).map(|e| (*e).clone())
    }

    pub fn toggle(&mut self) {
        if let Some(entry) = self.current().filter(|e| !e.is_dir)
            && !self.ticks.remove(&entry.path)
        {
            self.ticks.insert(entry.path);
        }
    }

    pub fn untick(&mut self, path: &Path) {
        self.ticks.remove(path);
    }

    pub fn clear_ticks(&mut self) {
        self.ticks.clear();
    }

    pub fn set_query(&mut self, query: String) {
        self.query = query;
        self.cursor = 0;
    }

    pub fn show_hidden(&self) -> bool {
        self.show_hidden
    }

    pub fn set_show_hidden(&mut self, show: bool) -> io::Result<()> {
        self.show_hidden = show;
        // Also unticks files that are no longer listed.
        self.reload()
    }

    pub fn move_cursor(&mut self, by: isize) {
        let last = self.visible().len().saturating_sub(1);
        self.cursor = self.cursor.saturating_add_signed(by).min(last);
    }

    /// Opens the folder under the cursor. Does nothing on a file.
    pub fn enter(&mut self) -> io::Result<()> {
        match self.current() {
            Some(entry) if entry.is_dir => self.change_to(entry.path),
            _ => Ok(()),
        }
    }

    pub fn up(&mut self) -> io::Result<()> {
        let Some(parent) = self.dir.parent().map(Path::to_path_buf) else {
            return Ok(());
        };
        let from = self.dir.clone();
        self.change_to(parent)?;
        self.put_cursor_on(&from);
        Ok(())
    }

    /// Reads the folder again, keeping the cursor and ticks where possible.
    pub fn reload(&mut self) -> io::Result<()> {
        let current = self.current();
        self.entries = list(&self.dir, self.show_hidden)?;
        let entries = &self.entries;
        self.ticks.retain(|t| entries.iter().any(|e| e.path == *t));
        self.move_cursor(0);
        if let Some(entry) = current {
            self.put_cursor_on(&entry.path);
        }
        Ok(())
    }

    fn change_to(&mut self, dir: PathBuf) -> io::Result<()> {
        // Read it first, so that a failure leaves everything as it was.
        self.entries = list(&dir, self.show_hidden)?;
        self.dir = dir;
        self.clear_ticks();
        self.set_query(String::new());
        Ok(())
    }

    fn put_cursor_on(&mut self, path: &Path) {
        if let Some(place) = self.visible().iter().position(|e| e.path == path) {
            self.cursor = place;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::TempDir;

    fn folder() -> TempDir {
        let dir = tempfile::tempdir().unwrap();
        for name in ["b.txt", "Apple.txt", ".hidden"] {
            fs::write(dir.path().join(name), "12345").unwrap();
        }
        fs::create_dir(dir.path().join("music")).unwrap();
        fs::write(dir.path().join("music/song.ogg"), "la").unwrap();
        dir
    }

    fn browser(dir: &TempDir) -> Browser {
        Browser::open(dir.path().to_path_buf()).unwrap()
    }

    fn names(browser: &Browser) -> Vec<&str> {
        browser.visible().iter().map(|e| e.name.as_str()).collect()
    }

    fn put_cursor_on(browser: &mut Browser, name: &str) {
        browser.cursor = names(browser).iter().position(|n| *n == name).unwrap();
    }

    #[test]
    fn folders_first_then_names() {
        let dir = folder();
        assert_eq!(names(&browser(&dir)), ["music", "Apple.txt", "b.txt"]);
    }

    #[test]
    fn hidden_files_are_skipped() {
        let dir = folder();
        let entries = list(dir.path(), false).unwrap();
        assert!(entries.iter().all(|e| e.name != ".hidden"));
        assert_eq!(entries[1].size, 5);
    }

    #[test]
    fn search_ignores_case() {
        let dir = folder();
        let mut browser = browser(&dir);
        browser.set_query("APP".into());
        assert_eq!(names(&browser), ["Apple.txt"]);
    }

    #[test]
    fn ticks_survive_search() {
        let dir = folder();
        let mut browser = browser(&dir);
        put_cursor_on(&mut browser, "b.txt");
        browser.toggle();
        browser.set_query("apple".into());
        browser.set_query(String::new());
        assert_eq!(browser.ticked(), [dir.path().join("b.txt")]);
        browser.untick(&dir.path().join("b.txt"));
        assert!(browser.ticked().is_empty());
    }

    #[test]
    fn changing_folder_clears_ticks() {
        let dir = folder();
        let mut browser = browser(&dir);
        put_cursor_on(&mut browser, "b.txt");
        browser.toggle();
        put_cursor_on(&mut browser, "music");
        browser.enter().unwrap();
        assert_eq!(names(&browser), ["song.ogg"]);
        assert!(browser.ticked().is_empty());
        browser.up().unwrap();
        assert_eq!(browser.dir, dir.path());
        assert_eq!(names(&browser)[browser.cursor], "music");
    }

    #[test]
    fn folders_cannot_be_ticked() {
        let dir = folder();
        let mut browser = browser(&dir);
        put_cursor_on(&mut browser, "music");
        browser.toggle();
        assert!(browser.ticked().is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn odd_names_keep_their_path() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("-my file\n.txt");
        fs::write(&path, "").unwrap();
        let mut browser = browser(&dir);
        browser.toggle();
        assert_eq!(browser.ticked(), [path]);
    }

    #[test]
    fn deleted_folder_returns_error_and_keeps_state() {
        let dir = folder();
        let mut browser = browser(&dir);
        put_cursor_on(&mut browser, "music");
        fs::remove_dir_all(dir.path().join("music")).unwrap();
        assert!(browser.enter().is_err());
        assert_eq!(browser.dir, dir.path());
        assert_eq!(names(&browser).len(), 3);
    }

    #[test]
    fn cursor_stays_in_range_after_search() {
        let dir = folder();
        let mut browser = browser(&dir);
        browser.move_cursor(99);
        assert_eq!(browser.cursor, 2);
        browser.set_query("apple".into());
        assert_eq!(browser.cursor, 0);
        browser.move_cursor(-5);
        assert_eq!(browser.cursor, 0);
        browser.set_query("nothing matches".into());
        browser.move_cursor(1);
        browser.toggle();
        assert_eq!(browser.cursor, 0);
    }

    #[test]
    fn reload_drops_ticks_for_deleted_files() {
        let dir = folder();
        let mut browser = browser(&dir);
        put_cursor_on(&mut browser, "b.txt");
        browser.toggle();
        fs::remove_file(dir.path().join("b.txt")).unwrap();
        fs::write(dir.path().join("new.txt"), "").unwrap();
        browser.reload().unwrap();
        assert_eq!(names(&browser), ["music", "Apple.txt", "new.txt"]);
        assert!(browser.ticked().is_empty());
    }

    #[test]
    fn hidden_files_can_be_shown_and_hidden() {
        let dir = folder();
        let mut browser = browser(&dir);
        browser.set_show_hidden(true).unwrap();
        assert_eq!(names(&browser), ["music", ".hidden", "Apple.txt", "b.txt"]);
        put_cursor_on(&mut browser, ".hidden");
        browser.toggle();
        browser.set_show_hidden(false).unwrap();
        assert_eq!(names(&browser), ["music", "Apple.txt", "b.txt"]);
        // Otherwise a file nobody can see would still be sent.
        assert!(browser.ticked().is_empty());
    }

    #[test]
    fn hidden_files_stay_shown_in_the_next_folder() {
        let dir = folder();
        fs::write(dir.path().join("music/.cover"), "").unwrap();
        let mut browser = browser(&dir);
        browser.set_show_hidden(true).unwrap();
        browser.enter().unwrap();
        assert_eq!(names(&browser), [".cover", "song.ogg"]);
    }
}
