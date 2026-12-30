use super::library::Library;
use super::profile::Profile;
use super::profile_config::ProfileConfig;
use super::route::Route;
use crate::browser::fingerprint::FingerprintConfig;
use crate::core::clock::new_sync_uuid;
use crate::core::clock::now;
use crate::core::limits::KEEP_PROXY_SENTINEL;
use crate::core::limits::MAX_CREATE_BATCH;
use crate::core::limits::MAX_PROFILES;
use crate::core::validation::label;
use crate::core::vault::Result;
use std::collections::BTreeMap;
use std::collections::HashSet;

impl Library {
    pub(crate) fn next_profile_ids(&self, count: usize) -> Result<std::ops::Range<u32>> {
        if count > MAX_PROFILES.saturating_sub(self.profiles.len()) {
            return Err(format!("最多支持 {MAX_PROFILES} 个窗口").into());
        }
        let end = self
            .next_id
            .checked_add(u32::try_from(count)?)
            .ok_or("没有可用的窗口编号")?;
        let ids = self.next_id..end;
        if self.next_id == 0 || self.profiles.iter().any(|p| ids.contains(&p.id)) {
            return Err("窗口编号冲突，请检查本地数据".into());
        }
        Ok(ids)
    }

    pub fn get(&self, id: u32) -> Result<&Profile> {
        self.profiles
            .iter()
            .find(|p| p.id == id)
            .ok_or_else(|| "找不到指定的浏览器窗口".into())
    }

    pub fn get_mut(&mut self, id: u32) -> Result<&mut Profile> {
        self.profiles
            .iter_mut()
            .find(|p| p.id == id)
            .ok_or_else(|| "找不到指定的浏览器窗口".into())
    }

    pub fn find_by_sync_uuid(&self, sync_uuid: &str) -> Option<&Profile> {
        let target = sync_uuid.trim();
        if target.is_empty() {
            return None;
        }
        self.profiles
            .iter()
            .find(|p| p.sync_uuid.eq_ignore_ascii_case(target))
    }

    pub fn find_by_sync_uuid_mut(&mut self, sync_uuid: &str) -> Option<&mut Profile> {
        let target = sync_uuid.trim();
        if target.is_empty() {
            return None;
        }
        self.profiles
            .iter_mut()
            .find(|p| p.sync_uuid.eq_ignore_ascii_case(target))
    }

    /// Lazily assigns unique immutable UUIDv4 `sync_uuid` values to any legacy profile
    /// lacking one (or deduplicates collisions). Returns `true` if any profile changed.
    pub fn ensure_sync_uuids(&mut self) -> bool {
        let mut seen = HashSet::with_capacity(self.profiles.len());
        let mut changed = false;
        for p in &mut self.profiles {
            if p.ensure_sync_uuid() {
                changed = true;
            }
            let key = p.sync_uuid.to_ascii_lowercase();
            if !seen.insert(key) {
                p.sync_uuid = new_sync_uuid();
                seen.insert(p.sync_uuid.to_ascii_lowercase());
                changed = true;
            }
            if p.sync_revision == 0 {
                p.sync_revision = 1;
                changed = true;
            }
        }
        changed
    }

    pub fn ensure_group(&mut self, group: &str) {
        if !group.is_empty() && !self.groups.iter().any(|g| g == group) {
            self.groups.push(group.to_owned());
        }
    }

    pub fn save_profile(
        &mut self,
        id: u32,
        mut config: ProfileConfig,
        count: usize,
    ) -> Result<Vec<u32>> {
        if id > 0 {
            let existing_proxy = self.get(id)?.config.proxy.clone();
            if config.proxy == KEEP_PROXY_SENTINEL {
                config.proxy = existing_proxy;
            }
            config.normalize()?;
            let group = config.group.clone();
            let p = self.get_mut(id)?;
            p.config = config;
            p.bump_sync_revision();
            self.ensure_group(&group);
            return Ok(vec![id]);
        }

        if !(1..=MAX_CREATE_BATCH).contains(&count) {
            return Err("单次最多批量创建 500 个窗口".into());
        }
        let ids = self.next_profile_ids(count)?;
        if config.proxy == KEEP_PROXY_SENTINEL {
            config.proxy.clear();
        }
        config.normalize()?;
        let base_name = config.name.clone();
        let group = config.group.clone();
        let ts = now();
        let mut created_ids = Vec::with_capacity(count);
        for (i, pid) in ids.clone().enumerate() {
            let mut item = config.clone();
            if count > 1 {
                let prefix: String = base_name.chars().take(34).collect();
                item.name = format!("{prefix} {:02}", i + 1);
                item.fingerprint = config.fingerprint.randomize_for_batch(i);
            }
            self.profiles.push(Profile {
                id: pid,
                config: item,
                created: ts,
                modified: ts,
                sync_uuid: new_sync_uuid(),
                sync_to_phone: false,
                sync_revision: 1,
                mobile_fingerprint: None,
                last_synced_from_phone_at: None,
                phone_handoff_pending: false,
                ..Default::default()
            });
            created_ids.push(pid);
        }
        self.next_id = ids.end;
        self.ensure_group(&group);
        Ok(created_ids)
    }

    pub fn clone_profile(&mut self, id: u32) -> Result<Profile> {
        if self.profiles.len() >= MAX_PROFILES {
            return Err(format!("最多支持 {MAX_PROFILES} 个窗口").into());
        }
        let src = self.get(id)?.clone();
        let mut config = src.config.clone();
        let base: String = config.name.chars().take(33).collect();
        let mut candidate = format!("{base} 副本");
        let mut n = 2u32;
        while self.profiles.iter().any(|p| p.config.name == candidate) {
            candidate = format!("{base} 副本 {n}");
            n += 1;
        }
        config.name = candidate;
        config.fingerprint = FingerprintConfig::generate(
            Some(&config.fingerprint.os),
            Some(&config.fingerprint),
            "noise",
            None,
        );
        let ids = self.next_profile_ids(1)?;
        let pid = ids.start;
        self.next_id = ids.end;
        let ts = now();
        let cloned = Profile {
            id: pid,
            config,
            color: src.color,
            created: ts,
            modified: ts,
            sync_uuid: new_sync_uuid(),
            sync_to_phone: false,
            sync_revision: 1,
            mobile_fingerprint: None,
            last_synced_from_phone_at: None,
            phone_handoff_pending: false,
            ..Default::default()
        };
        self.profiles.push(cloned.clone());
        Ok(cloned)
    }

    /// Smart batch derivation from a source profile in one atomic operation:
    /// - Inherits project, extensions, bookmarks, startup pages, runtime & window preferences
    /// - Optionally generates strictly pairwise-unique 46-item fingerprints (Seed / MAC / DeviceName)
    /// - Optionally auto-assigns proxies from a chosen proxy group (with unique-only anti-collision guard)
    #[allow(clippy::too_many_arguments)]
    pub fn batch_clone_profile(
        &mut self,
        source_id: u32,
        count: usize,
        name_prefix: &str,
        start_index: u32,
        unique_fingerprints: bool,
        proxy_group: Option<&str>,
        unique_proxy_only: bool,
        fastest_healthy_only: bool,
        align_major: Option<&str>,
    ) -> Result<Vec<Profile>> {
        if !(1..=100).contains(&count) {
            return Err("单次批量衍生克隆数量范围为 1～100 个".into());
        }
        let ids = self.next_profile_ids(count)?;
        start_index
            .checked_add((count - 1) as u32)
            .ok_or("名称序号超出范围")?;
        let src = self.get(source_id)?.clone();
        let raw_prefix = if name_prefix.trim().is_empty() {
            src.config.name.clone()
        } else {
            label(name_prefix, 32, true)?
        };
        let prefix: String = raw_prefix.chars().take(32).collect();

        // Resolve optional proxy pool candidates
        let assigned_routes: Vec<Option<Route>> =
            if let Some(grp) = proxy_group.map(str::trim).filter(|g| !g.is_empty()) {
                let bound_addrs: HashSet<String> = self
                    .profiles
                    .iter()
                    .filter(|p| p.trashed == 0 && !p.archived && !p.config.proxy.is_empty())
                    .map(|p| p.config.proxy.clone())
                    .collect();
                let mut candidates: Vec<Route> = self
                    .routes
                    .iter()
                    .filter(|r| match grp {
                        "__all__" => true,
                        "__ungrouped__" => r.group.is_empty(),
                        other => r.group == other,
                    })
                    .cloned()
                    .collect();
                if fastest_healthy_only {
                    candidates.retain(|r| r.last_error.is_empty());
                    if candidates.is_empty() {
                        return Err(format!(
                            "代理分组「{grp}」中没有健康可用线路（均处于异常/超时状态），已拦截分配"
                        )
                        .into());
                    }
                    candidates.sort_by_key(|r| {
                        let bound_rank: u8 = u8::from(bound_addrs.contains(&r.address));
                        let probed_rank: u8 = u8::from(r.last_latency_ms.is_none());
                        let lat = r.last_latency_ms.unwrap_or(u64::MAX / 2);
                        (bound_rank, probed_rank, lat, r.created)
                    });
                }
                if unique_proxy_only {
                    candidates.retain(|r| !bound_addrs.contains(&r.address));
                }
                if candidates.is_empty() {
                    return Err(format!("所选代理分组「{grp}」中没有可分配的代理节点").into());
                }
                if unique_proxy_only && candidates.len() < count {
                    return Err(format!(
                        "独享模式下可用未分配代理仅剩 {} 条，不足以分配给 {} 个衍生窗口",
                        candidates.len(),
                        count
                    )
                    .into());
                }
                (0..count)
                    .map(|i| Some(candidates[i % candidates.len()].clone()))
                    .collect()
            } else {
                vec![None; count]
            };

        let mut used_seeds: HashSet<u64> = self
            .profiles
            .iter()
            .map(|p| p.config.fingerprint.seed)
            .collect();
        let mut used_macs: HashSet<String> = self
            .profiles
            .iter()
            .map(|p| p.config.fingerprint.mac_address.clone())
            .collect();
        let mut used_devices: HashSet<String> = self
            .profiles
            .iter()
            .map(|p| p.config.fingerprint.device_name.clone())
            .collect();

        let ts = now();
        let mut created = Vec::with_capacity(count);
        for (i, (pid, maybe_route)) in ids.clone().zip(assigned_routes).enumerate() {
            let mut config = src.config.clone();
            config.name = format!("{prefix} {:02}", start_index.saturating_add(i as u32));

            if unique_fingerprints {
                let mut fp = FingerprintConfig::generate(
                    Some(&src.config.fingerprint.os),
                    Some(&src.config.fingerprint),
                    "all",
                    align_major.filter(|s| !s.trim().is_empty()),
                );
                // Preserve source's explicit timezone/language/WebRTC/noise preferences when non-default
                fp.timezone_mode = src.config.fingerprint.timezone_mode.clone();
                fp.timezone = src.config.fingerprint.timezone.clone();
                fp.language_mode = src.config.fingerprint.language_mode.clone();
                fp.languages = src.config.fingerprint.languages.clone();
                fp.webrtc = src.config.fingerprint.webrtc.clone();
                fp.canvas = src.config.fingerprint.canvas.clone();
                fp.audio = src.config.fingerprint.audio.clone();
                fp.webgl_image = src.config.fingerprint.webgl_image.clone();
                fp.webgl_metadata = src.config.fingerprint.webgl_metadata.clone();
                fp.client_rects = src.config.fingerprint.client_rects.clone();

                // Guarantee strict pairwise uniqueness for Seed, MAC, and Device Name
                let mut salt = (i as u64) + 1;
                while used_seeds.contains(&fp.seed)
                    || used_macs.contains(&fp.mac_address)
                    || used_devices.contains(&fp.device_name)
                {
                    let rerolled = fp.randomize_for_batch(salt as usize);
                    fp.seed = rerolled.seed;
                    fp.mac_address = rerolled.mac_address;
                    fp.device_name = rerolled.device_name;
                    salt += 1;
                }
                used_seeds.insert(fp.seed);
                used_macs.insert(fp.mac_address.clone());
                used_devices.insert(fp.device_name.clone());
                config.fingerprint = fp;
            }

            if let Some(route) = maybe_route {
                config.proxy = route.address.clone();
                if !route.timezone.is_empty() {
                    config.fingerprint.timezone_mode = "custom".into();
                    config.fingerprint.timezone = route.timezone.clone();
                }
                if !route.country_code.is_empty() {
                    config.fingerprint.language_mode = "custom".into();
                    config.fingerprint.languages =
                        crate::network::geo_policy::languages_for_country(&route.country_code);
                }
            }

            config.normalize()?;
            let derived = Profile {
                id: pid,
                config,
                bookmarks: src.bookmarks.clone(),
                bookmark_titles: src.bookmark_titles.clone(),
                color: src.color,
                created: ts,
                modified: ts,
                sync_uuid: new_sync_uuid(),
                sync_to_phone: false,
                sync_revision: 1,
                mobile_fingerprint: None,
                last_synced_from_phone_at: None,
                phone_handoff_pending: false,
                ..Default::default()
            };
            created.push(derived);
        }
        self.next_id = ids.end;
        self.profiles.extend(created.iter().cloned());
        let src_group = src.config.group.clone();
        self.ensure_group(&src_group);
        Ok(created)
    }

    pub fn delete_profiles(&mut self, ids: &[u32], permanent: bool) {
        let set: HashSet<u32> = ids.iter().copied().collect();
        if permanent {
            self.profiles.retain(|p| !set.contains(&p.id));
            for acc in &mut self.accounts {
                if set.contains(&acc.profile_id) {
                    acc.profile_id = 0;
                }
            }
        } else {
            let ts = now();
            for p in &mut self.profiles {
                if set.contains(&p.id) {
                    p.archived = true;
                    p.trashed = ts;
                    p.pinned = false;
                }
            }
        }
    }

    pub fn restore_profiles(&mut self, ids: &[u32]) {
        let set: HashSet<u32> = ids.iter().copied().collect();
        for p in &mut self.profiles {
            if set.contains(&p.id) {
                p.archived = false;
                p.trashed = 0;
                p.modified = now();
            }
        }
    }

    pub fn reorder_profiles(&mut self, ordered_ids: &[u32]) {
        let mut order: BTreeMap<u32, usize> = BTreeMap::new();
        for (idx, &id) in ordered_ids.iter().enumerate() {
            order.entry(id).or_insert(idx);
        }
        self.profiles
            .sort_by_key(|p| order.get(&p.id).copied().unwrap_or(usize::MAX));
    }
}
