use super::library::Library;
use super::route::DeduplicateRoutesReport;
use super::route::Route;
use crate::core::clock::now;
use crate::core::limits::MAX_CREATE_BATCH;
use crate::core::validation::label;
use crate::core::vault::Result;
use crate::network::address::normalize_proxy_line;
use std::collections::BTreeMap;
use std::collections::HashSet;

impl Library {
    /// Safely deduplicates routes with identical `(scheme, host, port, credentials)` while keeping
    /// the healthiest/fastest probed entry and remapping bound profiles with 0 broken links.
    pub fn deduplicate_routes(&mut self) -> DeduplicateRoutesReport {
        use crate::network::address::proxy_parts;

        let canonical_key = |addr: &str| -> String {
            match proxy_parts(addr) {
                Ok(Some(p)) => {
                    let auth = p
                        .credentials
                        .as_ref()
                        .map(|(u, pw)| format!("{u}:{pw}"))
                        .unwrap_or_default();
                    format!(
                        "{}|{}|{}|{}",
                        p.scheme,
                        p.host.to_ascii_lowercase(),
                        p.port,
                        auth
                    )
                }
                _ => addr.trim().to_ascii_lowercase(),
            }
        };

        let route_score = |r: &Route| -> (u8, u64, u8, u64) {
            // Lower tuple is better!
            let health_rank = if r.last_error.is_empty() && r.last_latency_ms.is_some() {
                0
            } else if r.last_error.is_empty() {
                1
            } else {
                2
            };
            let latency = r.last_latency_ms.unwrap_or(u64::MAX / 2);
            let geo_rank = if !r.country_code.is_empty() { 0 } else { 1 };
            (health_rank, latency, geo_rank, r.created)
        };

        let mut grouped: BTreeMap<String, Vec<usize>> = BTreeMap::new();
        for (idx, r) in self.routes.iter().enumerate() {
            grouped
                .entry(canonical_key(&r.address))
                .or_default()
                .push(idx);
        }

        let mut keep_flags = vec![false; self.routes.len()];
        let mut remap_addrs: BTreeMap<String, String> = BTreeMap::new();
        let mut removed = 0usize;

        for indices in grouped.values() {
            let Some(&best_idx) = indices
                .iter()
                .min_by_key(|&&idx| route_score(&self.routes[idx]))
            else {
                continue;
            };
            keep_flags[best_idx] = true;
            let winner_addr = self.routes[best_idx].address.clone();
            let mut merged_group = self.routes[best_idx].group.clone();
            let mut merged_note = self.routes[best_idx].note.clone();

            for &idx in indices {
                if idx == best_idx {
                    continue;
                }
                removed += 1;
                let dup_addr = self.routes[idx].address.clone();
                if dup_addr != winner_addr {
                    remap_addrs.insert(dup_addr, winner_addr.clone());
                }
                if merged_group.is_empty() && !self.routes[idx].group.is_empty() {
                    merged_group = self.routes[idx].group.clone();
                }
                if merged_note.is_empty() && !self.routes[idx].note.is_empty() {
                    merged_note = self.routes[idx].note.clone();
                }
            }
            self.routes[best_idx].group = merged_group;
            self.routes[best_idx].note = merged_note;
        }

        let mut kept_routes = Vec::with_capacity(self.routes.len().saturating_sub(removed));
        for (idx, r) in self.routes.drain(..).enumerate() {
            if keep_flags[idx] {
                kept_routes.push(r);
            }
        }
        self.routes = kept_routes;

        let mut remapped_profiles = 0usize;
        if !remap_addrs.is_empty() {
            for p in &mut self.profiles {
                if let Some(target_addr) = remap_addrs.get(&p.config.proxy) {
                    p.config.proxy = target_addr.clone();
                    p.modified = now();
                    remapped_profiles += 1;
                }
            }
        }

        DeduplicateRoutesReport {
            removed,
            kept: self.routes.len(),
            remapped_profiles,
        }
    }

    pub fn save_route(
        &mut self,
        id: Option<&str>,
        name: &str,
        address: &str,
        note: &str,
        group: &str,
    ) -> Result<Route> {
        let (parsed_name, normalized) = normalize_proxy_line(address)?;
        let final_name = if name.trim().is_empty() {
            parsed_name
        } else {
            label(name, 40, true)?
        };
        let note = label(note, 180, false)?;
        let group = label(group, 30, false)?;
        if let Some(id) = id.filter(|s| !s.is_empty())
            && let Some(existing) = self.routes.iter_mut().find(|r| r.id == id)
        {
            if existing.address != normalized {
                // Credentials may select different exits on the same host.
                *existing = Route {
                    id: existing.id.clone(),
                    address: normalized,
                    created: existing.created,
                    ..Default::default()
                };
            }
            existing.name = final_name;
            existing.note = note;
            existing.group = group;
            return Ok(existing.clone());
        }
        let route = Route {
            id: Route::new_id(),
            name: final_name,
            address: normalized,
            note,
            group,
            created: now(),
            ..Default::default()
        };
        self.routes.push(route.clone());
        Ok(route)
    }

    pub fn batch_import_routes(&mut self, raw_text: &str, group: &str) -> Result<usize> {
        let group = label(group, 30, false)?;
        let lines: Vec<&str> = raw_text
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty() && !l.starts_with('#'))
            .collect();
        if lines.is_empty() || lines.len() > MAX_CREATE_BATCH {
            return Err("每次可批量导入 1～500 条代理".into());
        }
        let mut staged = Vec::with_capacity(lines.len());
        let mut seen: HashSet<String> = self.routes.iter().map(|r| r.address.clone()).collect();
        for (idx, line) in lines.iter().enumerate() {
            let (name, addr) =
                normalize_proxy_line(line).map_err(|e| format!("第 {} 行 · {e}", idx + 1))?;
            if !seen.insert(addr.clone()) {
                return Err(format!("第 {} 行的代理已存在", idx + 1).into());
            }
            staged.push(Route {
                id: Route::new_id(),
                name,
                address: addr,
                group: group.clone(),
                created: now(),
                ..Default::default()
            });
        }
        let count = staged.len();
        self.routes.extend(staged);
        Ok(count)
    }

    pub fn delete_routes(&mut self, ids: &[String]) {
        let set: HashSet<&str> = ids.iter().map(String::as_str).collect();
        self.routes.retain(|r| !set.contains(r.id.as_str()));
    }
}
