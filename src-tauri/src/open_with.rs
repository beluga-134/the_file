//! open_with.rs —— 打开方式规则（config/open_with.json）。
//!
//! 双击/回车打开文件时先查这里的规则：命中 → 用规则指定的程序打开
//! （典型用法：代码/文本文件统一交给 lite-xl）；没命中或没有配置文件 → 系统默认关联
//! （fileops.rs shell_open 的 ShellExecuteW "open"，与资源管理器一致）。目录不走规则。
//!
//! 配置是 JSON 数组，按顺序匹配，先命中先用：
//! ```text
//! [
//!   { "name": "代码/文本文件 → lite-xl",
//!     "ext": [".py", ".sh", ".json", "Makefile"],
//!     "exe": "E:/qq_codex/the_code/app/lite-xl.exe",
//!     "args": ["%1"] }
//! ]
//! ```
//! - ext：不分大小写，带不带点都行；也可以写完整文件名（给 Makefile / Dockerfile 这类
//!   没扩展名的文件用）；"*" = 任意文件
//! - exe：打开程序（正反斜杠都行）
//! - args：可省略；"%1" = 被打开的文件路径，不写 = 只传文件路径
//!
//! 每次打开都现读文件：改完即生效，不用重启。JSON 写坏 → 报错（前端 toast 指出文件与原因），
//! 不悄悄回落系统默认（否则改错了还不自知）。

use std::path::Path;

use serde::Deserialize;

use crate::fileops::norm_win;

/// 配置文件名（与 bookmarks.json 同在 exe 旁的 config/，定位逻辑见 lib.rs 的 config_path）
pub const CONFIG_FILE: &str = "open_with.json";

/// 一条打开规则，字段含义见模块头注释
#[derive(Deserialize)]
pub struct OpenWithRule {
    /// 备注名，只给人看（报错时带上）
    #[serde(default)]
    pub name: String,
    /// 扩展名 / 完整文件名列表；"*" = 任意文件
    #[serde(default)]
    pub ext: Vec<String>,
    /// 打开程序
    pub exe: String,
    /// 参数，"%1" = 被打开的文件；省略 = 只传文件
    #[serde(default)]
    pub args: Vec<String>,
}

/// 配置全文 = 规则数组
pub type OpenWithConfig = Vec<OpenWithRule>;

/// 一次启动：ShellExecuteW 的 lpFile / lpParameters / lpDirectory
pub struct Launch {
    pub file: String,
    pub params: String,
    pub dir: Option<String>,
}

/// 解析配置文件内容；写坏 / 缺 exe → Err（serde 的原因带行列号，直接可定位）
pub fn parse(text: &str) -> Result<OpenWithConfig, String> {
    // 记事本存成"UTF-8 带 BOM"时开头多一个 BOM，不剥掉 serde_json 会报 expected value
    let rules: Vec<OpenWithRule> = serde_json::from_str(text.trim_start_matches('\u{feff}'))
        .map_err(|e| format!("不是合法的打开方式配置：{e}"))?;
    for (i, r) in rules.iter().enumerate() {
        if r.exe.trim().is_empty() {
            return Err(format!("第 {} 条规则（{}）没写 exe", i + 1, r.name));
        }
    }
    Ok(rules)
}

/// 文件名 + 小写扩展名（没有扩展名 = 空串；与 dir_list 给前端的 ext 同一口径）
fn name_and_ext(path: &Path) -> (String, String) {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    (name, ext)
}

/// 规则是否命中该文件：ext 里的每一项跟"完整文件名"或"扩展名"比较（都不分大小写，
/// 项开头的点可有可无），"*" 命中一切。
fn rule_hits(rule: &OpenWithRule, file_name: &str, ext: &str) -> bool {
    rule.ext.iter().any(|raw| {
        let raw = raw.trim();
        if raw.is_empty() {
            return false;
        }
        if raw == "*" || raw.eq_ignore_ascii_case(file_name) {
            return true;
        }
        match raw.strip_prefix('.') {
            Some(e) => !e.is_empty() && e.eq_ignore_ascii_case(ext),
            None => raw.eq_ignore_ascii_case(ext),
        }
    })
}

/// 单个参数 → 命令行片段：先去掉手写时习惯包的一层引号，再把 %1 换成文件路径，最后按需补引号
fn quote_arg(arg: &str, target: &str) -> String {
    let a = arg.trim().trim_matches('"');
    if a.is_empty() {
        return String::new();
    }
    // 路径整体只包一层引号（Windows 文件名不允许含 "，不会拼出破损的命令行）
    if a.contains("%1") {
        return format!("\"{}\"", a.replace("%1", target));
    }
    if a.contains(|c| c == ' ' || c == '\t') {
        format!("\"{a}\"")
    } else {
        a.to_string()
    }
}

/// 按规则生成启动命令；没写 args 就只传文件路径。工作目录取文件所在目录。
fn launch_of(rule: &OpenWithRule, target: &str) -> Launch {
    let args: Vec<String> = if rule.args.is_empty() {
        vec!["%1".to_string()]
    } else {
        rule.args.clone()
    };
    let params = args
        .iter()
        .map(|a| quote_arg(a, target))
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    Launch {
        file: norm_win(&rule.exe),
        params,
        dir: Path::new(target)
            .parent()
            .map(|p| p.to_string_lossy().into_owned()),
    }
}

/// 查规则：文件命中首条规则 → 启动命令；目录 / 没有配置文件 → None（走系统默认）。
/// 配置读不了或写坏 → Err（调用方直接当打开失败报给前端）。
pub fn plan(target: &str) -> Result<Option<Launch>, String> {
    let Some(cfg) = crate::config_path(CONFIG_FILE) else {
        return Ok(None);
    };
    let path = Path::new(target);
    if !path.is_file() {
        return Ok(None);
    }
    let text = std::fs::read_to_string(&cfg)
        .map_err(|e| format!("读取 {} 失败：{e}（配置文件请存成 UTF-8）", cfg.display()))?;
    let rules = parse(&text).map_err(|e| format!("{}：{e}", cfg.display()))?;
    let (file_name, ext) = name_and_ext(path);
    Ok(rules
        .iter()
        .find(|r| rule_hits(r, &file_name, &ext))
        .map(|r| launch_of(r, target)))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"[
        { "name": "代码 → lite-xl", "ext": [".py", "SH", "Makefile", ".gitignore"], "exe": "E:/app/lite-xl.exe" },
        { "name": "其余", "ext": ["*"], "exe": "other.exe", "args": ["-n", "\"%1\""] }
    ]"#;

    /// 文件名命中的是第几条规则（None = 都没命中，走系统默认）
    fn hit(rules: &[OpenWithRule], file: &str) -> Option<usize> {
        let (name, ext) = name_and_ext(Path::new(file));
        rules.iter().position(|r| rule_hits(r, &name, &ext))
    }

    #[test]
    fn ext_is_case_insensitive_and_dot_optional() {
        let r = parse(SAMPLE).unwrap();
        assert_eq!(hit(&r, "a.PY"), Some(0));
        assert_eq!(hit(&r, "x.sh"), Some(0));
        assert_eq!(hit(&r, "dir with space\\b.Sh"), Some(0));
        // 第一条没列 .txt → 落到第二条的 "*"
        assert_eq!(hit(&r, "a.txt"), Some(1));
    }

    #[test]
    fn full_name_matches_extensionless_files() {
        let r = parse(SAMPLE).unwrap();
        assert_eq!(hit(&r, "makefile"), Some(0));
        assert_eq!(hit(&r, ".gitignore"), Some(0));
        assert_eq!(hit(&r, "archive.tar.gz"), Some(1));
    }

    #[test]
    fn no_rules_means_system_default() {
        let r = parse("[]").unwrap();
        assert_eq!(hit(&r, "a.py"), None);
    }

    #[test]
    fn default_args_is_the_quoted_file_path() {
        let r = parse(SAMPLE).unwrap();
        let l = launch_of(&r[0], "E:\\a b\\c.py");
        assert_eq!(l.file, "E:\\app\\lite-xl.exe"); // 正斜杠已归一
        assert_eq!(l.params, "\"E:\\a b\\c.py\"");
        assert_eq!(l.dir.as_deref(), Some("E:\\a b"));
    }

    #[test]
    fn percent_one_in_args() {
        let r = parse(SAMPLE).unwrap();
        let l = launch_of(&r[1], "C:\\x\\y.txt");
        assert_eq!(l.params, "-n \"C:\\x\\y.txt\""); // 手写的 "%1" 不会套成双层引号
    }

    #[test]
    fn broken_config_is_an_error() {
        assert!(parse("{").is_err());
        assert!(parse(r#"[{ "ext": [".py"] }]"#).is_err()); // 缺 exe
        assert!(parse(r#"[{ "ext": [".py"], "exe": "  " }]"#).is_err()); // exe 是空白
    }

    #[test]
    fn bom_and_unknown_fields_are_tolerated() {
        assert!(parse("\u{feff}[]").unwrap().is_empty());
        assert!(parse(r#"[{ "exe": "a.exe", "ext": [".a"], "note": "随手备注" }]"#).is_ok());
    }

    #[test]
    fn shipped_config_sends_code_files_to_lite_xl() {
        // 仓库里实际发布的那份 config/open_with.json
        let text = include_str!("../../config/open_with.json");
        let rules = parse(text).unwrap();
        for f in ["a.py", "b.sh", "c.JSON", "d.txt", "e.R", "Makefile"] {
            assert_eq!(hit(&rules, f), Some(0), "{f} 应命中第 1 条规则");
        }
        let want = r"E:\qq_codex\the_code\app\lite-xl.exe";
        assert_eq!(norm_win(&rules[0].exe), want);
        assert_eq!(launch_of(&rules[0], "E:\\dir\\f.py").file, want);
        for f in ["a.pdf", "b.xlsx", "c.html", "setup.exe", "z.bat", "noext"] {
            assert_eq!(hit(&rules, f), None, "{f} 应走系统默认");
        }
    }
}
