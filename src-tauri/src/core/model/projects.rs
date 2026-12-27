use super::library::Library;
use super::session::ProjectSummary;
use crate::core::clock::now;
use crate::core::validation::label;
use crate::core::vault::Result;
use std::collections::BTreeMap;
use std::collections::HashSet;

impl Library {
    pub fn save_project(&mut self, name: &str) -> Result<()> {
        let name = label(name, 30, true)?;
        if name == "默认项目" {
            return Err("不能使用保留项目名".into());
        }
        if self.groups.iter().any(|g| g == &name) {
            return Err("该项目已存在".into());
        }
        self.groups.push(name);
        Ok(())
    }

    pub fn rename_project(&mut self, old: &str, new_name: &str) -> Result<()> {
        let new_name = label(new_name, 30, true)?;
        if old.is_empty() || old == "默认项目" || new_name == "默认项目" {
            return Err("不能重命名默认项目".into());
        }
        if old != new_name && self.groups.iter().any(|g| g == &new_name) {
            return Err("目标项目名称已存在".into());
        }
        for g in &mut self.groups {
            if g == old {
                *g = new_name.clone();
            }
        }
        for p in &mut self.profiles {
            if p.config.group == old {
                p.config.group = new_name.clone();
                p.modified = now();
            }
        }
        self.prefs.rename_project(old, &new_name);
        Ok(())
    }

    pub fn delete_project(&mut self, name: &str) {
        if name.is_empty() {
            return;
        }
        self.groups.retain(|g| g != name);
        for p in &mut self.profiles {
            if p.config.group == name {
                p.config.group.clear();
                p.modified = now();
            }
        }
        self.prefs.rename_project(name, "");
    }

    pub fn update_tag(&mut self, old: &str, new_name: &str, color: u8) -> Result<()> {
        let new_name = label(new_name, 16, old.is_empty())?;
        if color > 7 || new_name.contains([',', '，', '、']) {
            return Err("请检查标签名称或颜色".into());
        }
        if !old.is_empty() {
            self.prefs.tags.remove(old);
            for p in &mut self.profiles {
                if p.config.tags.iter().any(|t| t == old) {
                    p.config.tags.retain(|t| t != old);
                    if !new_name.is_empty() && !p.config.tags.contains(&new_name) {
                        p.config.tags.push(new_name.clone());
                    }
                    p.modified = now();
                }
            }
        }
        if !new_name.is_empty() {
            self.prefs.tags.insert(new_name, color);
        }
        Ok(())
    }

    pub fn project_summaries(&self, running_ids: &HashSet<u32>) -> Vec<ProjectSummary> {
        let mut names = vec![String::new()];
        let mut seen = HashSet::new();
        seen.insert(String::new());
        for g in &self.groups {
            if !g.is_empty() && seen.insert(g.clone()) {
                names.push(g.clone());
            }
        }
        let mut tallies: BTreeMap<&str, (usize, usize)> = BTreeMap::new();
        for p in &self.profiles {
            if p.archived {
                continue;
            }
            if !p.config.group.is_empty() && seen.insert(p.config.group.clone()) {
                names.push(p.config.group.clone());
            }
            let entry = tallies.entry(p.config.group.as_str()).or_insert((0, 0));
            entry.0 += 1;
            if running_ids.contains(&p.id) {
                entry.1 += 1;
            }
        }
        let fav_set: HashSet<&str> = self
            .prefs
            .favorite_projects
            .iter()
            .map(String::as_str)
            .collect();
        let mut summaries: Vec<ProjectSummary> = names
            .into_iter()
            .map(|name| {
                let (count, running) = tallies.get(name.as_str()).copied().unwrap_or((0, 0));
                let favorite = fav_set.contains(name.as_str());
                let layout = self
                    .prefs
                    .project_layouts
                    .get(&name)
                    .cloned()
                    .unwrap_or_else(|| "grid".into());
                ProjectSummary {
                    label: if name.is_empty() {
                        "默认项目".into()
                    } else {
                        name.clone()
                    },
                    name,
                    count,
                    running,
                    favorite,
                    layout,
                }
            })
            .collect();
        summaries.sort_by_key(|s| !s.favorite);
        summaries
    }
}
