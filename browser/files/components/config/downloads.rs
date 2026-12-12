// SPDX-License-Identifier: MPL-2.0
//! In-process handoff between the network task and the native download shelf.
//! Only the shell can supply the destination or approve a write.
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

static DIRECTORY: OnceLock<PathBuf> = OnceLock::new();
static JOBS: Mutex<Vec<Arc<Job>>> = Mutex::new(Vec::new());
static PROMPT: AtomicBool = AtomicBool::new(false);
static NEXT: AtomicU64 = AtomicU64::new(1);
static REVISION: AtomicU64 = AtomicU64::new(0);

pub fn initialize(path: Option<PathBuf>) {
    if let Some(path) = path.filter(|p| p.is_absolute()) {
        let _ = DIRECTORY.set(path);
    }
}

pub fn directory() -> Option<&'static Path> {
    DIRECTORY.get().map(PathBuf::as_path)
}

pub fn revision() -> u64 {
    REVISION.load(Ordering::Acquire)
}

// The queue is shared across windows. Only the focused window may
// consume a notification, and old prompts must never reopen in new windows.
pub fn take_prompt() -> bool {
    PROMPT.load(Ordering::Acquire) && PROMPT.swap(false, Ordering::AcqRel)
}

pub fn list() -> Vec<Arc<Job>> {
    JOBS.lock().unwrap().clone()
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum State {
    Waiting,
    Running,
    Finishing,
    Saved,
    Failed,
    Cancelled,
}

impl State {
    pub fn live(self) -> bool {
        matches!(self, Self::Waiting | Self::Running | Self::Finishing)
    }
}

pub struct Job {
    pub id: u64,
    pub offered: std::time::Instant,
    pub source: String,
    pub total: Option<u64>,
    name: Mutex<String>,
    received: AtomicU64,
    state: Mutex<State>,
}

impl Job {
    pub fn offer(source: String, name: String, total: Option<u64>) -> Option<Arc<Self>> {
        directory()?;
        let mut jobs = JOBS.lock().unwrap();
        if jobs.iter().filter(|j| j.state().live()).count() >= 6 {
            return None;
        }
        if jobs.len() >= 32 {
            let i = jobs.iter().position(|j| !j.state().live())?;
            jobs.remove(i);
        }
        let job = Arc::new(Self {
            offered: std::time::Instant::now(),
            id: NEXT.fetch_add(1, Ordering::Relaxed),
            source,
            total,
            name: Mutex::new(safe_name(&name)),
            state: Mutex::new(State::Waiting),
            received: AtomicU64::new(0),
        });
        jobs.push(job.clone());
        PROMPT.store(true, Ordering::Release);
        REVISION.fetch_add(1, Ordering::Release);
        Some(job)
    }
    pub fn name(&self) -> String {
        self.name.lock().unwrap().clone()
    }
    pub fn state(&self) -> State {
        *self.state.lock().unwrap()
    }
    pub fn received(&self) -> u64 {
        self.received.load(Ordering::Relaxed)
    }
    pub fn progress(&self, n: u64) {
        self.received.store(n, Ordering::Relaxed);
    }

    pub fn change(&self, from: State, to: State) -> bool {
        let mut state = self.state.lock().unwrap();
        if *state != from {
            return false;
        }
        *state = to;
        REVISION.fetch_add(1, Ordering::Release);
        true
    }

    pub fn cancel(&self) {
        if !self.change(State::Waiting, State::Cancelled) {
            self.change(State::Running, State::Cancelled);
        }
    }

    pub fn finish(&self, result: std::io::Result<String>) {
        match result {
            Ok(name) => {
                *self.name.lock().unwrap() = name;
                self.change(State::Finishing, State::Saved);
            }
            Err(_) => {
                self.change(State::Running, State::Failed);
                self.change(State::Finishing, State::Failed);
            }
        }
    }
}

pub fn clear_finished() {
    JOBS.lock().unwrap().retain(|job| job.state().live());
    REVISION.fetch_add(1, Ordering::Release);
}

// A server-supplied filename must be one ordinary Windows path component.
// Strip path segments, alternate data streams, controls and bidi overrides.
fn safe_name(input: &str) -> String {
    let leaf = input.rsplit(['/', '\\']).next().unwrap_or_default();
    let mut name: String = leaf.chars().filter(|c| !c.is_control() &&
        !matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{200e}' | '\u{200f}'))
        .map(|c| if "<>:\"|?*".contains(c) { '_' } else { c })
        .take(110).collect();
    name = name.trim_matches([' ', '.']).to_owned();
    if name.is_empty() {
        return "download.bin".into();
    }
    let stem = name
        .split('.')
        .next()
        .unwrap()
        .trim_end()
        .to_ascii_uppercase();
    if matches!(
        stem.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) || ["COM", "LPT"].iter().any(|p| {
        stem.strip_prefix(*p)
            .is_some_and(|n| n.chars().count() == 1 && "0123456789¹²³".contains(n))
    }) {
        name.insert(0, '_');
    }
    name
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn filenames_are_single_components() {
        assert_eq!(safe_name("../..\\x/CON.txt. "), "_CON.txt");
        assert_eq!(safe_name("NUL"), "_NUL");
        assert_eq!(safe_name(".."), "download.bin");
        assert_eq!(safe_name("text:stream\u{202e}.csv"), "text_stream.csv");
        assert_eq!(safe_name("Файл 01.zip"), "Файл 01.zip");
    }
}
