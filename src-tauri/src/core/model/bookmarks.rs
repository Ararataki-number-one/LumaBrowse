use super::profile::Profile;
use crate::core::clock::now;
use crate::core::validation::label;
use crate::core::vault::Result;
use crate::network::address::valid;
use serde::Deserialize;
use serde::Serialize;
use std::collections::BTreeMap;
use std::collections::HashSet;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct BookmarkItem {
    pub title: String,
    pub url: String,
}

impl Profile {
    pub fn bookmarks_list(&self) -> Vec<BookmarkItem> {
        self.bookmarks
            .iter()
            .map(|url| {
                let title = self
                    .bookmark_titles
                    .get(url)
                    .cloned()
                    .filter(|t| !t.trim().is_empty())
                    .unwrap_or_else(|| {
                        url::Url::parse(url)
                            .ok()
                            .and_then(|u| u.host_str().map(str::to_owned))
                            .unwrap_or_else(|| url.clone())
                    });
                BookmarkItem {
                    title,
                    url: url.clone(),
                }
            })
            .collect()
    }

    pub fn set_bookmarks(&mut self, items: Vec<BookmarkItem>) -> Result<()> {
        if items.len() > 200 {
            return Err("单个窗口最多保存 200 个书签".into());
        }
        let mut urls = Vec::new();
        let mut titles = BTreeMap::new();
        let mut seen = HashSet::new();
        for item in items {
            let url = item.url.trim().to_owned();
            if url.is_empty() {
                continue;
            }
            if !valid(&url) {
                return Err(format!("无效的书签网址（需 http:// 或 https:// 开头）：{url}").into());
            }
            let title = label(&item.title, 80, false)?;
            if seen.insert(url.clone()) {
                urls.push(url.clone());
            }
            if !title.is_empty() {
                titles.insert(url, title);
            }
        }
        self.bookmarks = urls;
        self.bookmark_titles = titles;
        self.bump_sync_revision();
        Ok(())
    }

    pub fn merge_bookmarks(&mut self, items: &[BookmarkItem]) -> Result<usize> {
        let mut existing: HashSet<String> = self.bookmarks.iter().cloned().collect();
        let mut added = 0usize;
        for item in items {
            let url = item.url.trim().to_owned();
            if url.is_empty() {
                continue;
            }
            if !valid(&url) {
                return Err(format!("无效的书签网址（需 http:// 或 https:// 开头）：{url}").into());
            }
            let title = label(&item.title, 80, false)?;
            if existing.insert(url.clone()) {
                if self.bookmarks.len() >= 200 {
                    break;
                }
                self.bookmarks.push(url.clone());
                added += 1;
            }
            if !title.is_empty() {
                self.bookmark_titles.insert(url, title);
            }
        }
        if added > 0 || !items.is_empty() {
            self.bump_sync_revision();
        } else {
            self.modified = now();
        }
        Ok(added)
    }
}
