// Copyright 2026 Nautilus contributors. SPDX-License-Identifier: MPL-2.0
use std::io;
use std::path::{Path, PathBuf};

use url::Url;

type Entry = (String, String);

pub(crate) struct Bookmarks {
    path: Option<PathBuf>,
    entries: Vec<Entry>,
}

impl Bookmarks {
    pub(crate) fn load(profile: Option<&Path>) -> io::Result<Self> {
        let path = profile.map(|p| p.join("bookmarks.json"));
        let entries = match path.as_deref().map(std::fs::read).transpose() {
            Ok(Some(bytes)) => serde_json::from_slice::<Vec<Entry>>(&bytes)?,
            Ok(None) => vec![],
            Err(error) if error.kind() == io::ErrorKind::NotFound => vec![],
            Err(error) => return Err(error),
        };
        let entries = entries
            .into_iter()
            .filter(|(_, href)| {
                Url::parse(href).is_ok_and(|url| matches!(url.scheme(), "http" | "https"))
            })
            .collect();
        Ok(Self { path, entries })
    }

    pub(crate) fn entries(&self) -> &[Entry] {
        &self.entries
    }

    pub(crate) fn toggle(&mut self, title: &str, url: &Url) -> io::Result<()> {
        if !matches!(url.scheme(), "http" | "https") {
            return Ok(());
        }
        let path = self
            .path
            .as_deref()
            .ok_or_else(|| io::Error::other("Профиль недоступен"))?;
        let mut next = self.entries.clone();
        if let Some(i) = next.iter().position(|(_, href)| href == url.as_str()) {
            next.remove(i);
        } else {
            next.push((title.to_owned(), url.to_string()));
        }
        crate::nautilus::write_profile_file(path, &serde_json::to_vec(&next)?)?;
        self.entries = next;
        Ok(())
    }
}
