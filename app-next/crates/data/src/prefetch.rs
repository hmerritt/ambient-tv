//! A disposable hint for the launcher, dream and next transition. Feed metadata
//! and history stay authoritative even if Android evicts any of the files.
use super::{millis, read, save, History, Item, Store, HISTORY_LOCK};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

#[cfg(test)]
mod tests;

#[derive(Serialize, Deserialize)]
struct Prepared {
    after: String,
    link: String,
}

impl Store {
    /// Claim the loading title once per installation, across feeds and surfaces.
    /// This lives alongside history in noBackupFilesDir, outside the evictable cache.
    pub fn take_startup_title(&self) -> bool {
        let Some(files) = self.history.parent() else {
            return false;
        };
        if std::fs::File::create_new(files.join("startup-seen")).is_err() {
            return false;
        }
        // Migrate installs that already played media before the marker existed.
        let played = std::fs::read_dir(files).is_ok_and(|entries| {
            entries
                .flatten()
                .any(|entry| entry.file_name().to_string_lossy().starts_with("seen-v2-"))
        });
        !played
            && !self
                .cached_feed()
                .is_some_and(|feed| feed.value.iter().any(|i| self.ready(i)))
    }

    pub(super) fn history(&self) -> History {
        read(&self.history).unwrap_or_default()
    }

    pub(super) fn ready(&self, item: &Item) -> bool {
        if item.video() {
            self.video_ready(&item.link)
        } else {
            self.photo_path(&item.link)
                .metadata()
                .is_ok_and(|m| m.is_file() && m.len() > 0)
        }
    }

    pub(super) fn prepared<'a>(&self, history: &History, choices: &[&'a Item]) -> Option<&'a Item> {
        let saved: Prepared = read(&self.next)?;
        if saved.after != history.last {
            return None;
        }
        choices
            .iter()
            .copied()
            .find(|i| i.link == saved.link && self.ready(i))
    }

    /// Use the previous list immediately for a local hit. In that case the
    /// post-display job refreshes it while the viewer sees the first asset.
    pub async fn playback(
        &self,
        resume: Option<Item>,
        current: Option<&Item>,
        single: bool,
        photos_only: bool,
        excluded: &HashSet<String>,
    ) -> (Vec<Item>, Option<Item>) {
        let choose = |items: &[Item]| {
            resume
                .clone()
                .or_else(|| self.select(items, current, single, photos_only, excluded))
        };
        if let Some(cached) = self.cached_feed() {
            let item = choose(&cached.value);
            if cached.expires > millis()
                || resume.is_some()
                || item.as_ref().is_some_and(|i| self.ready(i))
            {
                return (cached.value, item);
            }
            if let Some(items) = self.refresh().await {
                let item = choose(&items);
                return (items, item);
            }
            return (cached.value, item);
        }
        let items = self.refresh().await.unwrap_or_default();
        let item = choose(&items);
        (items, item)
    }

    /// Run after committing the displayed item. No decoder, bitmap or player
    /// queue is needed. Dropping this future cancels speculative network I/O.
    pub async fn prefetch(
        &self,
        current: &Item,
        single: bool,
        excluded: &HashSet<String>,
    ) -> Option<Item> {
        self.video_cache.clear_prepared();
        let items = self.feed().await?;
        let next = self.select(&items, Some(current), single, false, excluded)?;
        if next.video() {
            self.prefetch_video(&next.link).await?;
        } else {
            self.download_photo(&next.link, true).await?;
        }
        // A different surface may have advanced the same feed during the download.
        let _guard = HISTORY_LOCK.lock().ok()?;
        if self.history().last != current.link {
            return None;
        }
        save(
            &self.next,
            &Prepared {
                after: current.link.clone(),
                link: next.link.clone(),
            },
        )
        .then_some(next)
    }
}
