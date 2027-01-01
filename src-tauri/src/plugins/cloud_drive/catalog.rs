use serde::Serialize;

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CloudWorkspaceDef {
    pub provider_id: &'static str,
    pub name: &'static str,
    pub home_url: &'static str,
    pub accent: &'static str,
    pub desc: &'static str,
}

pub fn builtin_cloud_workspaces() -> Vec<CloudWorkspaceDef> {
    vec![
        CloudWorkspaceDef {
            provider_id: "baidu",
            name: "百度网盘",
            home_url: "https://pan.baidu.com/",
            accent: "#2563EB",
            desc: "支持 pan.baidu.com 分享链接与 4 位提取码自动识别",
        },
        CloudWorkspaceDef {
            provider_id: "quark",
            name: "夸克网盘",
            home_url: "https://pan.quark.cn/",
            accent: "#4F46E5",
            desc: "高频极速资源转存，支持隔离窗持久登录",
        },
        CloudWorkspaceDef {
            provider_id: "aliyun",
            name: "阿里云盘",
            home_url: "https://www.alipan.com/",
            accent: "#6366F1",
            desc: "支持 alipan.com 与 aliyundrive.com 双域名识别",
        },
        CloudWorkspaceDef {
            provider_id: "pan123",
            name: "123云盘",
            home_url: "https://www.123pan.com/",
            accent: "#0EA5E9",
            desc: "支持 123pan / 123684 / 123865 / 123912 全镜像域名",
        },
        CloudWorkspaceDef {
            provider_id: "lanzou",
            name: "蓝奏云",
            home_url: "https://pc.woozooo.com/",
            accent: "#0284C7",
            desc: "自动识别全系 lanzou* 短链与访问密码",
        },
        CloudWorkspaceDef {
            provider_id: "pan115",
            name: "115网盘",
            home_url: "https://115.com/",
            accent: "#0D9488",
            desc: "大文件离线与隔离 Cookie 独立环境管理",
        },
        CloudWorkspaceDef {
            provider_id: "tianyi",
            name: "天翼云盘",
            home_url: "https://cloud.189.cn/",
            accent: "#EA580C",
            desc: "支持 cloud.189.cn 分享链接与访问码提取",
        },
        CloudWorkspaceDef {
            provider_id: "caiyun",
            name: "中国移动云盘",
            home_url: "https://yun.139.com/",
            accent: "#059669",
            desc: "支持 caiyun.139.com 与 yun.139.com 免限速工作区",
        },
        CloudWorkspaceDef {
            provider_id: "gdrive",
            name: "Google Drive",
            home_url: "https://drive.google.com/",
            accent: "#16A34A",
            desc: "海外团队协作盘，推荐绑定独立海外代理窗口",
        },
        CloudWorkspaceDef {
            provider_id: "onedrive",
            name: "OneDrive",
            home_url: "https://onedrive.live.com/",
            accent: "#0369A1",
            desc: "支持 1drv.ms / onedrive.live.com / SharePoint 链接",
        },
        CloudWorkspaceDef {
            provider_id: "terabox",
            name: "TeraBox",
            home_url: "https://www.terabox.com/",
            accent: "#2563EB",
            desc: "支持 terabox.com / 1024tera.com 海外大空间盘",
        },
        CloudWorkspaceDef {
            provider_id: "weiyun",
            name: "腾讯微云",
            home_url: "https://www.weiyun.com/",
            accent: "#0284C7",
            desc: "支持 share.weiyun.com 分享链接与密码提取",
        },
    ]
}

pub(super) struct ProviderMatch {
    pub(super) id: &'static str,
    pub(super) name: &'static str,
    pub(super) home: &'static str,
    pub(super) is_cloud: bool,
}

pub(super) fn classify_host(host_raw: &str) -> ProviderMatch {
    let h = host_raw.trim().to_ascii_lowercase();
    if h == "pan.baidu.com" || h == "yun.baidu.com" || h.ends_with(".pan.baidu.com") {
        return ProviderMatch {
            id: "baidu",
            name: "百度网盘",
            home: "https://pan.baidu.com/",
            is_cloud: true,
        };
    }
    if h == "pan.quark.cn" || h.ends_with(".quark.cn") {
        return ProviderMatch {
            id: "quark",
            name: "夸克网盘",
            home: "https://pan.quark.cn/",
            is_cloud: true,
        };
    }
    if h == "alipan.com"
        || h.ends_with(".alipan.com")
        || h == "aliyundrive.com"
        || h.ends_with(".aliyundrive.com")
    {
        return ProviderMatch {
            id: "aliyun",
            name: "阿里云盘",
            home: "https://www.alipan.com/",
            is_cloud: true,
        };
    }
    if h == "123pan.com"
        || h.ends_with(".123pan.com")
        || h == "123pan.cn"
        || h.ends_with(".123pan.cn")
        || h == "123684.com"
        || h.ends_with(".123684.com")
        || h == "123865.com"
        || h.ends_with(".123865.com")
        || h == "123912.com"
        || h.ends_with(".123912.com")
    {
        return ProviderMatch {
            id: "pan123",
            name: "123云盘",
            home: "https://www.123pan.com/",
            is_cloud: true,
        };
    }
    if h.contains("lanzou") || h == "woozooo.com" || h.ends_with(".woozooo.com") {
        return ProviderMatch {
            id: "lanzou",
            name: "蓝奏云",
            home: "https://pc.woozooo.com/",
            is_cloud: true,
        };
    }
    if h == "drive.uc.cn" || h == "fast.uc.cn" {
        return ProviderMatch {
            id: "uc",
            name: "UC网盘",
            home: "https://drive.uc.cn/",
            is_cloud: true,
        };
    }
    if h == "115.com"
        || h.ends_with(".115.com")
        || h == "115cdn.com"
        || h.ends_with(".115cdn.com")
        || h == "anxia.com"
        || h.ends_with(".anxia.com")
    {
        return ProviderMatch {
            id: "pan115",
            name: "115网盘",
            home: "https://115.com/",
            is_cloud: true,
        };
    }
    if h == "cloud.189.cn" || h.ends_with(".189.cn") {
        return ProviderMatch {
            id: "tianyi",
            name: "天翼云盘",
            home: "https://cloud.189.cn/",
            is_cloud: true,
        };
    }
    if h == "caiyun.139.com" || h == "yun.139.com" || h.ends_with(".139.com") {
        return ProviderMatch {
            id: "caiyun",
            name: "中国移动云盘",
            home: "https://yun.139.com/",
            is_cloud: true,
        };
    }
    if h == "pan.xunlei.com" || h.ends_with(".xunlei.com") {
        return ProviderMatch {
            id: "xunlei",
            name: "迅雷云盘",
            home: "https://pan.xunlei.com/",
            is_cloud: true,
        };
    }
    if h == "mypikpak.com" || h.ends_with(".mypikpak.com") || h == "pikpak.me" {
        return ProviderMatch {
            id: "pikpak",
            name: "PikPak",
            home: "https://mypikpak.com/",
            is_cloud: true,
        };
    }
    if h.contains("ctfile")
        || h.ends_with("474b.com")
        || h.ends_with("545c.com")
        || h.ends_with("72k.us")
        || h.ends_with("tc5.us")
    {
        return ProviderMatch {
            id: "ctfile",
            name: "城通网盘",
            home: "https://www.ctfile.com/",
            is_cloud: true,
        };
    }
    if h == "cowtransfer.com" || h.ends_with(".cowtransfer.com") {
        return ProviderMatch {
            id: "cowtransfer",
            name: "奶牛快传",
            home: "https://cowtransfer.com/",
            is_cloud: true,
        };
    }
    if h == "wenshushu.cn" || h.ends_with(".wenshushu.cn") || h == "wss.ink" || h == "ws28.cn" {
        return ProviderMatch {
            id: "wenshushu",
            name: "文叔叔",
            home: "https://www.wenshushu.cn/",
            is_cloud: true,
        };
    }
    if h == "drive.google.com" || h == "docs.google.com" {
        return ProviderMatch {
            id: "gdrive",
            name: "Google Drive",
            home: "https://drive.google.com/",
            is_cloud: true,
        };
    }
    if h == "1drv.ms" || h == "onedrive.live.com" || h.ends_with(".sharepoint.com") {
        return ProviderMatch {
            id: "onedrive",
            name: "OneDrive",
            home: "https://onedrive.live.com/",
            is_cloud: true,
        };
    }
    if h == "mega.nz" || h == "mega.co.nz" {
        return ProviderMatch {
            id: "mega",
            name: "MEGA",
            home: "https://mega.nz/",
            is_cloud: true,
        };
    }
    if h == "terabox.com"
        || h.ends_with(".terabox.com")
        || h == "1024tera.com"
        || h.ends_with(".1024tera.com")
        || h == "teraboxapp.com"
        || h.ends_with(".teraboxapp.com")
        || h == "freeterabox.com"
        || h.ends_with(".freeterabox.com")
    {
        return ProviderMatch {
            id: "terabox",
            name: "TeraBox",
            home: "https://www.terabox.com/",
            is_cloud: true,
        };
    }
    if h == "weiyun.com" || h.ends_with(".weiyun.com") {
        return ProviderMatch {
            id: "weiyun",
            name: "腾讯微云",
            home: "https://www.weiyun.com/",
            is_cloud: true,
        };
    }
    ProviderMatch {
        id: "direct_http",
        name: "HTTP 直链",
        home: "",
        is_cloud: false,
    }
}
