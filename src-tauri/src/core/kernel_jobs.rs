//! Admission for downloads, local installation and repair. Never hold a
//! bookkeeping mutex over HTTP, extraction, file I/O or a UI callback.
use super::{RecoverLock, Result};
use std::{
    collections::BTreeMap,
    sync::{
        Arc, Mutex, Weak,
        atomic::{AtomicBool, Ordering},
    },
};

#[derive(Default)]
struct Active {
    downloads: BTreeMap<String, Weak<AtomicBool>>,
    maintenance: bool,
    closed: bool,
}
impl Active {
    fn reap(&mut self) {
        self.downloads.retain(|_, flag| flag.strong_count() != 0);
    }
}

#[derive(Default)]
pub(crate) struct KernelJobs(Mutex<Active>);

#[must_use]
pub(crate) struct Download {
    owner: Arc<KernelJobs>,
    key: String,
    pub flag: Arc<AtomicBool>,
}

#[must_use]
pub(crate) struct Maintenance(Arc<KernelJobs>);

impl KernelJobs {
    pub(crate) fn start(self: &Arc<Self>, id: &str) -> Result<Download> {
        if id.is_empty() || id.len() > 256 {
            return Err("内核编号无效".into());
        }
        let key = id.to_ascii_lowercase();
        let mut active = self.0.lock().or_recover();
        active.reap();
        if active.closed || active.maintenance {
            return Err("正在退出或维护内核，请稍后重试".into());
        }
        if active.downloads.contains_key(&key) {
            return Err("该内核正在下载或取消，请稍后重试".into());
        }
        if active.downloads.len() >= 6 {
            return Err("最多同时下载 6 个内核".into());
        }
        let flag = Arc::new(AtomicBool::new(false));
        active.downloads.insert(key.clone(), Arc::downgrade(&flag));
        Ok(Download {
            owner: self.clone(),
            key,
            flag,
        })
    }

    pub(crate) fn maintain(self: &Arc<Self>) -> Result<Maintenance> {
        let mut active = self.0.lock().or_recover();
        active.reap();
        if active.closed || active.maintenance || !active.downloads.is_empty() {
            return Err("仍有内核任务进行中，请稍后重试".into());
        }
        active.maintenance = true;
        Ok(Maintenance(self.clone()))
    }

    pub(crate) fn cancel(&self, id: &str) -> bool {
        if id.len() > 256 {
            return false;
        }
        let mut active = self.0.lock().or_recover();
        active.reap();
        let Some(flag) = active
            .downloads
            .get(&id.to_ascii_lowercase())
            .and_then(Weak::upgrade)
        else {
            return false;
        };
        flag.store(true, Ordering::Release);
        true
    }

    pub(crate) fn close(&self) {
        let mut active = self.0.lock().or_recover();
        active.closed = true;
        for flag in active.downloads.values().filter_map(Weak::upgrade) {
            flag.store(true, Ordering::Release);
        }
    }
}

impl Drop for Download {
    fn drop(&mut self) {
        self.flag.store(true, Ordering::Release);
        let mut active = self.owner.0.lock().or_recover();
        // A detached blocking verifier owns a clone until staging cleanup
        // completes. Leave its weak reservation in place until that point.
        if Arc::strong_count(&self.flag) == 1
            && active
                .downloads
                .get(&self.key)
                .is_some_and(|v| Weak::ptr_eq(v, &Arc::downgrade(&self.flag)))
        {
            active.downloads.remove(&self.key);
        }
    }
}
impl Drop for Maintenance {
    fn drop(&mut self) {
        self.0.0.lock().or_recover().maintenance = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dropped_download_cancels_but_verifier_keeps_staging_reserved() -> Result<()> {
        let jobs = Arc::new(KernelJobs::default());
        let first = jobs.start("kernel-A")?;
        let verifier = first.flag.clone();
        assert!(jobs.start("kernel-a").is_err());
        assert!(jobs.maintain().is_err());
        drop(first);
        assert!(verifier.load(Ordering::Acquire));
        assert!(jobs.maintain().is_err());
        assert!(jobs.start("Kernel-a").is_err());
        drop(verifier);
        let second = jobs.start("kernel-a")?;
        assert!(!second.flag.load(Ordering::Acquire));
        assert!(jobs.cancel("kerNel-A"));
        assert!(second.flag.load(Ordering::Acquire));
        drop(second);
        assert!(!jobs.cancel("kernel-a"));
        let clean = jobs.maintain()?;
        assert!(jobs.start("another").is_err());
        assert!(jobs.maintain().is_err());
        drop(clean);
        let all = (0..6)
            .map(|i| jobs.start(&format!("item-{i}")))
            .collect::<Result<Vec<_>>>()?;
        assert!(jobs.start("seventh").is_err());
        jobs.close();
        assert!(all.iter().all(|item| item.flag.load(Ordering::Acquire)));
        drop(all);
        assert!(jobs.start("after-close").is_err());
        Ok(())
    }
}
