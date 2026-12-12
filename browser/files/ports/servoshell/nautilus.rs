// Copyright 2026 Nautilus contributors. SPDX-License-Identifier: MPL-2.0
use std::cell::Cell;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::str::FromStr;

use servo::Preferences;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Mode {
    Ultra,
    Eco,
    #[default]
    Balanced,
    Speed,
}

impl FromStr for Mode {
    type Err = &'static str;

    fn from_str(name: &str) -> Result<Self, Self::Err> {
        match name.trim() {
            "ultra" | "potato" => Ok(Self::Ultra),
            "eco" => Ok(Self::Eco),
            "balanced" => Ok(Self::Balanced),
            "speed" => Ok(Self::Speed),
            _ => Err("expected potato, eco, balanced, or speed"),
        }
    }
}

impl Mode {
    pub(crate) const ALL: [Self; 4] = [Self::Ultra, Self::Eco, Self::Balanced, Self::Speed];

    fn key(self) -> &'static str {
        match self {
            Self::Ultra => "ultra",
            Self::Eco => "eco",
            Self::Balanced => "balanced",
            Self::Speed => "speed",
        }
    }

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Ultra => "Картошка",
            Self::Eco => "Экономия",
            Self::Balanced => "Баланс",
            Self::Speed => "Скорость",
        }
    }

    pub(crate) fn configure_display(self, millihertz: Option<u32>) {
        let (input, idle) = match self {
            Self::Ultra => (60, 20),
            Self::Eco => (60, 30),
            Self::Balanced => (90, 60),
            Self::Speed => (120, 120),
        };
        servo::browser_settings::pacing::configure(millihertz, input, idle);
    }

    pub(crate) fn apply(self, prefs: &mut Preferences) {
        // Servo applies this minimum only to timers of throttled documents.
        prefs.js_timers_minimum_duration = match self {
            Self::Ultra => 3000,
            Self::Eco => 1500,
            _ => prefs.js_timers_minimum_duration,
        };
        // The HTTP cache measures weight, not bytes. BFCache depth is per direction.
        let (http_weight, history_depth, layout, render, network, canvas) = match self {
            Self::Ultra => (96, 0, 1, 1, 2, 0),
            Self::Eco => (256, 1, 1, 1, 2, 0),
            Self::Balanced => (768, 3, 2, 2, 4, 2),
            Self::Speed => (3500, 10, 4, 4, 6, 3),
        };
        let cores = std::thread::available_parallelism().map_or(1, |n| n.get() as u64);
        prefs.gfx_texture_atlas_size = match self {
            Self::Ultra | Self::Eco => 512,
            Self::Balanced => 1024,
            Self::Speed => 2048,
        };
        if self != Self::Speed {
            // Ask SpiderMonkey to retain fewer spare chunks and collect earlier.
            prefs.js_mem_gc_empty_chunk_count_min = 0;
            prefs.js_mem_gc_malloc_threshold_base_mb = match self {
                Self::Ultra => 8,
                Self::Eco => 12,
                _ => 24,
            };
            prefs.js_mem_gc_high_frequency_heap_growth_max = match self {
                Self::Ultra => 150,
                Self::Eco => 170,
                _ => 220,
            };
        }
        prefs.network_http_cache_size = http_weight;
        prefs.session_history_max_length = history_depth;
        prefs.layout_threads = layout.min(cores);
        prefs.thread_pool_workers_max = render.min(cores);
        prefs.thread_pool_webrender_workers_max = render.min(cores);
        prefs.thread_pool_async_runtime_workers_max = network.min(cores);
        prefs.thread_pool_canvas_workers = canvas.min(cores);
    }
}

#[derive(Clone, Default)]
pub(crate) struct ModeSettings {
    pub(crate) active: Mode,
    pub(crate) next: Cell<Mode>,
    path: Option<PathBuf>,
}

impl ModeSettings {
    pub(crate) fn load(dir: Option<&Path>, override_mode: Option<Mode>) -> Self {
        let path = dir.map(|dir| dir.join("nautilus-mode"));
        let saved = path
            .as_ref()
            .and_then(|path| fs::read_to_string(path).ok())
            .and_then(|text| text.parse().ok())
            .unwrap_or_default();
        Self {
            active: override_mode.unwrap_or(saved),
            next: Cell::new(saved),
            path,
        }
    }

    pub(crate) fn save(&self, mode: Mode) -> io::Result<()> {
        let path = self
            .path
            .as_ref()
            .ok_or_else(|| io::Error::other("Профиль недоступен"))?;
        write_profile_file(path, mode.key().as_bytes())?;
        self.next.set(mode);
        Ok(())
    }
}

pub(crate) fn write_profile_file(path: &Path, contents: &[u8]) -> io::Result<()> {
    let temp = path.with_extension(format!("{}.tmp", std::process::id()));
    let mut file = fs::File::create(&temp)?;
    file.write_all(contents)?;
    file.sync_all()?;
    drop(file);
    fs::rename(temp, path)
}
