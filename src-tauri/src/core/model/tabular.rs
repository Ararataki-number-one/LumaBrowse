use super::profile_config::ProfileConfig;
use crate::core::limits::MAX_BATCH;
use crate::core::vault::Result;
use std::collections::HashSet;

/// CSV / TSV tabular importer (fail-closed on unknown or sensitive columns).
pub fn parse_tabular(text: &str) -> Result<Vec<ProfileConfig>> {
    let clean = text
        .trim_start_matches('\u{feff}')
        .trim_start_matches(['\n', '\r']);
    let first = clean.lines().next().ok_or("文件为空")?;
    let sep = if first.contains('\t') { '\t' } else { ',' };
    let data = split_csv_rows(clean, sep)?;
    if !(2..=MAX_BATCH + 1).contains(&data.len()) {
        return Err("表格需要一行表头以及 1 至 100 条窗口配置".into());
    }
    let mut names = HashSet::new();
    let mut keys = Vec::new();
    for raw in &data[0] {
        let field = match raw.to_lowercase().as_str() {
            "窗口名称" | "name" => "name",
            "项目" | "group" | "project" => "group",
            "标签" | "tags" => "tags",
            "启动网址" | "网址" | "urls" | "home" => "home",
            "备注" | "note" => "note",
            "搜索引擎" | "engine" => "engine",
            _ => return Err("表格只支持窗口名称、项目、标签、启动网址、搜索引擎和备注".into()),
        };
        if !names.insert(field) {
            return Err("表格中存在重复列".into());
        }
        keys.push(field);
    }
    if !names.contains("name") {
        return Err("缺少「窗口名称」列".into());
    }
    let mut result = Vec::new();
    for (n, line) in data.iter().enumerate().skip(1) {
        if line.len() != keys.len() {
            return Err(format!("第 {} 行的列数与表头不一致", n + 1).into());
        }
        let mut c = ProfileConfig::default();
        for (key, value) in keys.iter().zip(line) {
            if value.is_empty() {
                continue;
            }
            match *key {
                "name" => c.name = value.clone(),
                "group" => c.group = value.clone(),
                "note" => c.note = value.clone(),
                "engine" => {
                    c.engine = match value.to_lowercase().as_str() {
                        "必应" | "microsoft bing" => "bing".into(),
                        "百度" => "baidu".into(),
                        x => x.into(),
                    };
                }
                "tags" => {
                    c.tags = value
                        .split([',', '，', '|', '、'])
                        .map(str::to_owned)
                        .collect();
                }
                "home" => {
                    let mut list = value
                        .split(['|', '\n', '\r'])
                        .map(str::trim)
                        .filter(|v| !v.is_empty());
                    c.home = list.next().unwrap_or("").into();
                    c.pages = list.map(str::to_owned).collect();
                }
                _ => unreachable!(),
            }
        }
        c.normalize()
            .map_err(|e| format!("第 {} 行 · {e}", n + 1))?;
        result.push(c);
    }
    Ok(result)
}

pub(super) fn split_csv_rows(input: &str, separator: char) -> Result<Vec<Vec<String>>> {
    let mut rows = Vec::new();
    let (mut record, mut field) = (Vec::new(), String::new());
    let (mut quoted, mut end_quote) = (false, false);
    let mut chars = input.chars().peekable();
    while let Some(c) = chars.next() {
        if quoted {
            if c == '"' {
                if chars.peek() == Some(&'"') {
                    chars.next();
                    field.push('"');
                } else {
                    quoted = false;
                    end_quote = true;
                }
            } else {
                field.push(c);
            }
            continue;
        }
        if c == separator || matches!(c, '\n' | '\r') {
            record.push(field.trim().to_owned());
            field.clear();
            end_quote = false;
            if record.len() > 8 {
                return Err("表格列数过多".into());
            }
            if c != separator {
                if c == '\r' && chars.peek() == Some(&'\n') {
                    chars.next();
                }
                if record.iter().any(|s| !s.is_empty()) {
                    rows.push(std::mem::take(&mut record));
                } else {
                    record.clear();
                }
            }
            if rows.len() > MAX_BATCH + 1 {
                return Err("每次最多导入 100 个窗口".into());
            }
        } else if end_quote {
            if !c.is_whitespace() {
                return Err("结束引号后需要分隔符或换行".into());
            }
        } else if c == '"' && field.is_empty() {
            quoted = true;
        } else if c == '"' {
            return Err("字段中的引号需要用双引号转义".into());
        } else {
            field.push(c);
        }
    }
    if quoted {
        return Err("表格中的引号未闭合".into());
    }
    record.push(field.trim().to_owned());
    if record.iter().any(|s| !s.is_empty()) {
        rows.push(record);
    }
    Ok(rows)
}
