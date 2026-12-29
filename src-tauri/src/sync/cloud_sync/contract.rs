//! Operations and shared error vocabulary for the cloud sync service.

pub(super) type Result<T> = std::result::Result<T, &'static str>;

pub(super) const IO: &str = "无法读写云同步配置";
pub(super) const NET: &str = "连接失败，请检查服务地址和网络";
pub(super) const AUTH: &str = "访问被拒绝，请检查账号、密钥与权限";
pub(super) const MERGE: &str = "合并未完成，请检查本地存储";
pub(super) const LOCK: &str = "无法解密，请检查口令或 Windows 账户";
pub(super) const CONFLICT: &str = "云端备份已发生并发变更，请重新预览";
pub(super) const INVALID: &str = "云端清单无效";

pub enum Action {
    Test,
    Push,
    Preview,
    Restore(Vec<String>, bool),
}
