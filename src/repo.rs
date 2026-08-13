//! 中心仓库 (catalog) 基础设施：数据目录解析、custom 规则文件解析与校验。

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

use crate::config::CustomIntegration;

/// 中心仓库根目录：
/// 优先 `CMAKETOOL_REPOSITORIES` 环境变量，否则
/// `dirs::data_dir()/CMakeTools/repositories`（Linux 即 ~/.local/share/CMakeTools/repositories）。
pub fn repo_root() -> PathBuf {
    std::env::var_os("CMAKETOOL_REPOSITORIES")
        .filter(|dir| !dir.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            dirs::data_dir()
                .unwrap_or_else(|| PathBuf::from("."))
                .join("CMakeTools")
                .join("repositories")
        })
}

/// custom 包目录：<root>/custom
pub fn custom_dir() -> PathBuf {
    repo_root().join("custom")
}

/// vcpkg 规则目录：<root>/vcpkg
pub fn vcpkg_dir() -> PathBuf {
    repo_root().join("vcpkg")
}

/// 工具链模板目录：<root>/toolchains
pub fn toolchains_dir() -> PathBuf {
    repo_root().join("toolchains")
}

/// system 包规则目录：<root>/system
pub fn system_dir() -> PathBuf {
    repo_root().join("system")
}

/// 库自带宏的声明（system 映射表内）：bool 宏交互 Confirm、string 宏交互输入值。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum DefineKind {
    /// 裸宏（定义即启用，如 SDL_MAIN_HANDLED）
    #[default]
    Bool,
    /// 带值宏（如 SPDLOG_ACTIVE_LEVEL=info）
    String,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct DefineSpec {
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
    /// bool | string，缺省 bool
    #[serde(default)]
    pub kind: DefineKind,
    /// bool 宏的缺省选择（Confirm 默认值）
    #[serde(default)]
    pub default: bool,
    /// string 宏的输入提示（示例值，回车跳过）
    #[serde(default)]
    pub hint: Option<String>,
}

/// 单条 system 规则（对应 <root>/system/<pkg>/cmaketool.toml）。
/// system 包也走中心仓库映射表：链接 target 不能想当然拼 `<name>::<name>`，
/// 各家的真实 target（FindOpenMP 只定义 OpenMP::OpenMP_CXX、Boost 定义 Boost::headers
/// 等）写在规则里。
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct SystemRule {
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
    /// 只提供 config 包的库（fmt、spdlog、Qt6 等），需要 CONFIG 模式
    #[serde(default)]
    pub config: bool,
    /// 默认 COMPONENTS（Qt6 必须显式声明组件）
    #[serde(default)]
    pub components: Vec<String>,
    /// 默认（CXX 工程）链接 target 列表
    #[serde(default)]
    pub links: Vec<String>,
    /// C 工程的链接 target 列表（如 OpenMP 的 OpenMP_C），空则回退 links
    #[serde(default)]
    pub c_links: Vec<String>,
    /// 交互式提问版本号时的默认提示（None 表示不提示）
    #[serde(default)]
    pub version_hint: Option<String>,
    /// 库自带宏：选择集成时交互提问（bool Confirm / string 输入值）
    #[serde(default)]
    pub defines: Vec<DefineSpec>,
}

impl SystemRule {
    /// 读取 `<dir>/cmaketool.toml` 并解析为规则。
    pub fn load(dir: &Path) -> Result<SystemRule> {
        let path = dir.join("cmaketool.toml");
        let text = std::fs::read_to_string(&path)
            .with_context(|| format!("读取规则文件失败: {}", path.display()))?;
        toml::from_str(&text).with_context(|| format!("解析规则文件失败: {}", path.display()))
    }
}

/// 单条 custom 规则（对应 <root>/custom/<pkg>/cmaketool.toml）。
///
/// 相比 `config::CustomDep` 多了 name/description/min_cmake，version 放在本结构里。
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct CustomRule {
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub version: Option<String>,
    #[serde(default)]
    pub integration: CustomIntegration,
    #[serde(default)]
    pub target: Option<String>,
    #[serde(default)]
    pub subdir: Option<String>,
    #[serde(default)]
    pub include_dir: Option<String>,
    #[serde(default)]
    pub lib_dir: Option<String>,
    #[serde(default)]
    pub libs: Vec<String>,
    #[serde(default)]
    pub defines: Vec<String>,
    #[serde(default)]
    pub url: Option<String>,
    #[serde(default)]
    pub url_sha256: Option<String>,
    #[serde(default)]
    pub min_cmake: Option<String>,
    #[serde(default)]
    pub exclude_from_all: bool,
    #[serde(default)]
    pub system: bool,
    #[serde(default)]
    pub shallow: bool,
}

impl CustomRule {
    /// 读取 `<dir>/cmaketool.toml` 并解析为规则。
    pub fn load(dir: &Path) -> Result<CustomRule> {
        let path = dir.join("cmaketool.toml");
        let text = std::fs::read_to_string(&path)
            .with_context(|| format!("读取规则文件失败: {}", path.display()))?;
        toml::from_str(&text).with_context(|| format!("解析规则文件失败: {}", path.display()))
    }
}

/// 单条 vcpkg 规则（对应 <root>/vcpkg/<pkg>/cmaketool.toml）。
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct VcpkgRule {
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub port: Option<String>,
    #[serde(default)]
    pub link_name: Option<String>,
    #[serde(default)]
    pub features: Vec<String>,
    #[serde(default)]
    pub triplet: Option<String>,
    #[serde(default)]
    pub version: Option<String>,
    /// manifest 依赖的 "version>=" 约束
    #[serde(default)]
    pub version_min: Option<String>,
    /// manifest 顶层 builtin-baseline（锁定 vcpkg 仓库版本）
    #[serde(default)]
    pub baseline: Option<String>,
}

impl VcpkgRule {
    /// 读取 `<dir>/cmaketool.toml` 并解析为规则。
    pub fn load(dir: &Path) -> Result<VcpkgRule> {
        let path = dir.join("cmaketool.toml");
        let text = std::fs::read_to_string(&path)
            .with_context(|| format!("读取规则文件失败: {}", path.display()))?;
        toml::from_str(&text).with_context(|| format!("解析规则文件失败: {}", path.display()))
    }
}

/// 单条工具链模板规则（对应 <root>/toolchains/<name>/cmaketool.toml）。
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct ToolchainRule {
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub system_name: Option<String>,
    #[serde(default)]
    pub system_processor: Option<String>,
    #[serde(default)]
    pub c_compiler: Option<String>,
    #[serde(default)]
    pub cxx_compiler: Option<String>,
    #[serde(default)]
    pub sysroot: Option<String>,
    #[serde(default)]
    pub c_flags: Vec<String>,
    #[serde(default)]
    pub cxx_flags: Vec<String>,
    #[serde(default)]
    pub linker_flags: Vec<String>,
}

impl ToolchainRule {
    /// 读取 `<dir>/cmaketool.toml` 并解析为规则。
    pub fn load(dir: &Path) -> Result<ToolchainRule> {
        let path = dir.join("cmaketool.toml");
        let text = std::fs::read_to_string(&path)
            .with_context(|| format!("读取规则文件失败: {}", path.display()))?;
        toml::from_str(&text).with_context(|| format!("解析规则文件失败: {}", path.display()))
    }
}

/// 把规则包的 `<src_dir>/src/` 递归复制到 `<dest_dir>/third_party/<rule.name>/`，
/// 并把 cmaketool.toml 一并复制（溯源）。
/// 目标已存在时跳过，不覆盖（幂等）。
pub fn copy_into_project(rule: &CustomRule, src_dir: &Path, dest_dir: &Path) -> Result<()> {
    let dest_pkg = dest_dir.join("third_party").join(&rule.name);
    if dest_pkg.exists() {
        return Ok(());
    }
    let src = src_dir.join("src");
    if !src.is_dir() {
        bail!("custom 包 {} 缺少 src/ 目录: {}", rule.name, src.display());
    }
    copy_dir_recursive(&src, &dest_pkg)?;
    let rule_file = src_dir.join("cmaketool.toml");
    if rule_file.is_file() {
        std::fs::copy(&rule_file, dest_pkg.join("cmaketool.toml"))?;
    }
    Ok(())
}

fn copy_dir_recursive(from: &Path, to: &Path) -> Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let meta = entry.metadata()?;
        let src = entry.path();
        let dst = to.join(entry.file_name());
        if meta.is_dir() {
            copy_dir_recursive(&src, &dst)?;
        } else if meta.is_file() {
            std::fs::copy(&src, &dst)?;
        }
    }
    Ok(())
}

/// 列出某规则根目录下的包目录（排序，忽略隐藏/非目录项）。
/// 目录不存在时返回空。
fn rule_dirs(root: &Path) -> Result<Vec<PathBuf>> {
    if !root.is_dir() {
        return Ok(vec![]);
    }
    let mut dirs: Vec<PathBuf> = std::fs::read_dir(root)
        .with_context(|| format!("读取规则目录失败: {}", root.display()))?
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.is_dir())
        .collect();
    dirs.sort();
    Ok(dirs)
}

fn package_dirs() -> Result<Vec<PathBuf>> {
    rule_dirs(&custom_dir())
}

fn vcpkg_package_dirs() -> Result<Vec<PathBuf>> {
    rule_dirs(&vcpkg_dir())
}

fn toolchain_dirs() -> Result<Vec<PathBuf>> {
    rule_dirs(&toolchains_dir())
}

fn system_package_dirs() -> Result<Vec<PathBuf>> {
    rule_dirs(&system_dir())
}

/// 扫描中心仓库所有 system 包规则（跳过缺失 cmaketool.toml 或解析失败的目录）。
pub fn discover_system() -> Result<Vec<(PathBuf, SystemRule)>> {
    let mut out = Vec::new();
    for dir in system_package_dirs()? {
        if !dir.join("cmaketool.toml").is_file() {
            continue;
        }
        match SystemRule::load(&dir) {
            Ok(rule) => out.push((dir, rule)),
            Err(_) => continue, // 静默跳过，validate 会报告解析失败
        }
    }
    Ok(out)
}

/// 扫描中心仓库所有 custom 包规则。
/// - custom 目录不存在 → 空 vec
/// - 目录存在但没有 cmaketool.toml → 跳过（validate 中会提示，list-custom 静默跳过）
/// - 解析失败 → 跳过（validate 中会单独报告）
pub fn discover() -> Result<Vec<(PathBuf, CustomRule)>> {
    let mut out = Vec::new();
    for dir in package_dirs()? {
        if !dir.join("cmaketool.toml").is_file() {
            continue;
        }
        match CustomRule::load(&dir) {
            Ok(rule) => out.push((dir, rule)),
            Err(_) => continue, // 静默跳过，validate 会报告解析失败
        }
    }
    Ok(out)
}

/// 扫描中心仓库所有 vcpkg 包规则（跳过缺失 cmaketool.toml 或解析失败的目录）。
pub fn discover_vcpkg() -> Result<Vec<(PathBuf, VcpkgRule)>> {
    let mut out = Vec::new();
    for dir in vcpkg_package_dirs()? {
        if !dir.join("cmaketool.toml").is_file() {
            continue;
        }
        match VcpkgRule::load(&dir) {
            Ok(rule) => out.push((dir, rule)),
            Err(_) => continue, // 静默跳过，validate 会报告解析失败
        }
    }
    Ok(out)
}

/// 扫描中心仓库所有工具链模板（跳过缺失 cmaketool.toml 或解析失败的目录）。
pub fn discover_toolchains() -> Result<Vec<(PathBuf, ToolchainRule)>> {
    let mut out = Vec::new();
    for dir in toolchain_dirs()? {
        if !dir.join("cmaketool.toml").is_file() {
            continue;
        }
        match ToolchainRule::load(&dir) {
            Ok(rule) => out.push((dir, rule)),
            Err(_) => continue, // 静默跳过，validate 会报告解析失败
        }
    }
    Ok(out)
}

/// 校验中心仓库所有 custom 与 vcpkg 规则，打印每包 `✓ name` / `✗ name: 原因`。
/// 任一包校验失败即返回 Err（命令以非零退出码结束）。
pub fn validate_rules() -> Result<()> {
    let mut any_failed = false;

    println!("== custom 校验 ==");
    let custom_dirs = package_dirs()?;
    if custom_dirs.is_empty() {
        println!("  无 custom 包（仓库目录: {}）", custom_dir().display());
    } else {
        for dir in custom_dirs {
            match load_checked(&dir, CustomRule::load) {
                LoadOutcome::Missing => {
                    println!("⚠ {}: 缺少 cmaketool.toml，已跳过", dir_name(&dir));
                }
                LoadOutcome::ParseErr(e) => {
                    println!("✗ {}: 规则解析失败 — {e:#}", dir_name(&dir));
                    any_failed = true;
                }
                LoadOutcome::Loaded(rule) => match check_rule(&rule, &dir) {
                    Ok(()) => println!("✓ {}", rule.name),
                    Err(reason) => {
                        println!("✗ {}: {reason}", rule.name);
                        any_failed = true;
                    }
                },
            }
        }
    }

    println!("== vcpkg 校验 ==");
    let vcpkg_dirs = vcpkg_package_dirs()?;
    if vcpkg_dirs.is_empty() {
        println!("  无 vcpkg 包（仓库目录: {}）", vcpkg_dir().display());
    } else {
        for dir in vcpkg_dirs {
            match load_checked(&dir, VcpkgRule::load) {
                LoadOutcome::Missing => {
                    println!("⚠ {}: 缺少 cmaketool.toml，已跳过", dir_name(&dir));
                }
                LoadOutcome::ParseErr(e) => {
                    println!("✗ {}: 规则解析失败 — {e:#}", dir_name(&dir));
                    any_failed = true;
                }
                LoadOutcome::Loaded(rule) => match check_vcpkg_rule(&rule, &dir) {
                    Ok(()) => println!("✓ {}", rule.name),
                    Err(reason) => {
                        println!("✗ {}: {reason}", rule.name);
                        any_failed = true;
                    }
                },
            }
        }
    }

    println!("== system 校验 ==");
    let sys_dirs = system_package_dirs()?;
    if sys_dirs.is_empty() {
        println!("  无 system 包（仓库目录: {}）", system_dir().display());
    } else {
        for dir in sys_dirs {
            match load_checked(&dir, SystemRule::load) {
                LoadOutcome::Missing => {
                    println!("⚠ {}: 缺少 cmaketool.toml，已跳过", dir_name(&dir));
                }
                LoadOutcome::ParseErr(e) => {
                    println!("✗ {}: 规则解析失败 — {e:#}", dir_name(&dir));
                    any_failed = true;
                }
                LoadOutcome::Loaded(rule) => match check_system_rule(&rule, &dir) {
                    Ok(()) => println!("✓ {}", rule.name),
                    Err(reason) => {
                        println!("✗ {}: {reason}", rule.name);
                        any_failed = true;
                    }
                },
            }
        }
    }

    println!("== toolchains 校验 ==");
    let tc_dirs = toolchain_dirs()?;
    if tc_dirs.is_empty() {
        println!("  无工具链模板（仓库目录: {}）", toolchains_dir().display());
    } else {
        for dir in tc_dirs {
            match load_checked(&dir, ToolchainRule::load) {
                LoadOutcome::Missing => {
                    println!("⚠ {}: 缺少 cmaketool.toml，已跳过", dir_name(&dir));
                }
                LoadOutcome::ParseErr(e) => {
                    println!("✗ {}: 规则解析失败 — {e:#}", dir_name(&dir));
                    any_failed = true;
                }
                LoadOutcome::Loaded(rule) => match check_toolchain_rule(&rule, &dir) {
                    Ok(()) => println!("✓ {}", rule.name),
                    Err(reason) => {
                        println!("✗ {}: {reason}", rule.name);
                        any_failed = true;
                    }
                },
            }
        }
    }

    if any_failed {
        bail!("存在校验失败的规则");
    }
    Ok(())
}

enum LoadOutcome<T> {
    Missing,
    ParseErr(anyhow::Error),
    Loaded(T),
}

fn load_checked<T>(dir: &Path, load: fn(&Path) -> Result<T>) -> LoadOutcome<T> {
    if !dir.join("cmaketool.toml").is_file() {
        return LoadOutcome::Missing;
    }
    match load(dir) {
        Ok(rule) => LoadOutcome::Loaded(rule),
        Err(e) => LoadOutcome::ParseErr(e),
    }
}

fn dir_name(dir: &Path) -> String {
    dir.file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default()
}

/// 单条 vcpkg 规则校验：name 非空（否则失败），name 与目录名不一致时告警。
fn check_vcpkg_rule(rule: &VcpkgRule, dir: &Path) -> Result<(), String> {
    if rule.name.trim().is_empty() {
        return Err("name 不能为空".to_string());
    }
    if rule.name != dir_name(dir) {
        println!(
            "⚠ {}: 规则 name 与目录名不一致（{}）",
            rule.name,
            dir_name(dir)
        );
    }
    Ok(())
}

/// 单条 system 规则校验：name 非空（否则失败），name 与目录名不一致时告警，
/// links 为空时告警（会回退到 `<name>::<name>` 拼名）。
fn check_system_rule(rule: &SystemRule, dir: &Path) -> Result<(), String> {
    if rule.name.trim().is_empty() {
        return Err("name 不能为空".to_string());
    }
    if rule.name != dir_name(dir) {
        println!(
            "⚠ {}: 规则 name 与目录名不一致（{}）",
            rule.name,
            dir_name(dir)
        );
    }
    if rule.links.is_empty() {
        println!(
            "⚠ {}: 未声明 links，将回退链接 {}::{}",
            rule.name, rule.name, rule.name
        );
    }
    Ok(())
}

/// 单条工具链模板校验：name 非空（否则失败），name 与目录名不一致时告警。
fn check_toolchain_rule(rule: &ToolchainRule, dir: &Path) -> Result<(), String> {
    if rule.name.trim().is_empty() {
        return Err("name 不能为空".to_string());
    }
    if rule.name != dir_name(dir) {
        println!(
            "⚠ {}: 规则 name 与目录名不一致（{}）",
            rule.name,
            dir_name(dir)
        );
    }
    Ok(())
}

/// 单条规则内容校验（不校验 toml 语法本身，调用方已解析）。
fn check_rule(rule: &CustomRule, dir: &Path) -> Result<(), String> {
    let dir_name = dir
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default();
    if rule.name != dir_name {
        println!("⚠ {}: 规则 name 与目录名不一致（{dir_name}）", rule.name);
    }
    match rule.integration {
        CustomIntegration::FetchContent => {
            if rule.url.as_deref().is_none_or(|u| u.trim().is_empty()) {
                return Err("fetchcontent 集成必须声明非空 url".to_string());
            }
        }
        _ => {
            let src = dir.join("src");
            if !src.is_dir() {
                return Err(format!(
                    "缺少 src/ 目录（{} 集成需要本地源码）",
                    integration_str(rule.integration)
                ));
            }
            if rule.integration == CustomIntegration::Prebuilt {
                if let Some(inc) = rule.include_dir.as_deref() {
                    let p = src.join(inc);
                    if !p.exists() {
                        return Err(format!("include_dir '{inc}' 不存在: {}", p.display()));
                    }
                }
                if let Some(ld) = rule.lib_dir.as_deref() {
                    let p = src.join(ld);
                    if !p.exists() {
                        return Err(format!("lib_dir '{ld}' 不存在: {}", p.display()));
                    }
                }
            }
            if rule.integration == CustomIntegration::AddSubdirectory
                && let Some(sub) = rule.subdir.as_deref()
                && sub != "."
                && !src.join(sub).exists()
            {
                return Err(format!(
                    "subdir '{sub}' 不存在: {}",
                    src.join(sub).display()
                ));
            }
        }
    }
    if let Some(h) = rule.url_sha256.as_deref().filter(|h| !h.trim().is_empty())
        && (h.len() != 64 || !h.chars().all(|c| c.is_ascii_hexdigit()))
    {
        return Err("url_sha256 应为 64 位十六进制字符串".to_string());
    }
    Ok(())
}

/// list-custom 命令主体。
pub fn list_custom() -> Result<()> {
    let rules = discover()?;
    if rules.is_empty() {
        println!("中心仓库中暂无 custom 包。");
        println!("仓库目录: {}", custom_dir().display());
        println!("可通过环境变量 CMAKETOOL_REPOSITORIES 指定其他仓库根目录，");
        println!("例如: CMAKETOOL_REPOSITORIES=/path/to/repo cmaketool list-custom");
        return Ok(());
    }
    for (_, rule) in rules {
        let version = rule.version.as_deref().unwrap_or("?");
        println!(
            "{}  v{}  ({})  {}",
            rule.name,
            version,
            integration_str(rule.integration),
            rule.description.as_deref().unwrap_or("")
        );
    }
    Ok(())
}

pub(crate) fn integration_str(i: CustomIntegration) -> &'static str {
    match i {
        CustomIntegration::AddSubdirectory => "add_subdirectory",
        CustomIntegration::Prebuilt => "prebuilt",
        CustomIntegration::FetchContent => "fetchcontent",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    static ENV_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    #[test]
    fn discover_vcpkg_scans_repo() {
        let _guard = ENV_LOCK.lock().unwrap();
        let base = std::env::temp_dir().join("cmt-vcpkg-test-repo");
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(base.join("vcpkg/fmt")).unwrap();
        std::fs::create_dir_all(base.join("vcpkg/boost")).unwrap();
        std::fs::create_dir_all(base.join("vcpkg/stray")).unwrap();
        std::fs::write(
            base.join("vcpkg/fmt/cmaketool.toml"),
            "name = \"fmt\"\nport = \"fmt\"\nfeatures = [\"unicode\"]\ntriplet = \"x64-linux\"\n",
        )
        .unwrap();
        std::fs::write(
            base.join("vcpkg/boost/cmaketool.toml"),
            "name = \"boost\"\n",
        )
        .unwrap();
        // SAFETY: ENV_LOCK 已串行化，无其他测试同时修改该变量。
        unsafe { std::env::set_var("CMAKETOOL_REPOSITORIES", &base) };

        let rules = discover_vcpkg().unwrap();
        let names: Vec<String> = rules.iter().map(|(_, r)| r.name.clone()).collect();
        assert_eq!(names, vec!["boost", "fmt"]);

        let (_, fmt) = &rules[1];
        assert_eq!(fmt.port.as_deref(), Some("fmt"));
        assert_eq!(fmt.features, vec!["unicode"]);
        assert_eq!(fmt.triplet.as_deref(), Some("x64-linux"));

        // SAFETY: 与 set_var 对称，测试结束清理。
        unsafe { std::env::remove_var("CMAKETOOL_REPOSITORIES") };
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn vcpkg_rule_load_requires_name() {
        let base = std::env::temp_dir().join("cmt-vcpkg-load-test");
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        std::fs::write(
            base.join("cmaketool.toml"),
            "description = \"无 name 应解析失败\"\n",
        )
        .unwrap();
        assert!(VcpkgRule::load(&base).is_err());
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn discover_toolchains_scans_repo() {
        let _guard = ENV_LOCK.lock().unwrap();
        let base = std::env::temp_dir().join("cmt-toolchain-test-repo");
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(base.join("toolchains/arm-none-eabi")).unwrap();
        std::fs::create_dir_all(base.join("toolchains/stm32")).unwrap();
        std::fs::create_dir_all(base.join("toolchains/stray")).unwrap();
        std::fs::write(
            base.join("toolchains/arm-none-eabi/cmaketool.toml"),
            "name = \"arm-none-eabi\"\nsystem_processor = \"arm\"\nc_flags = [\"-mcpu=cortex-m4\"]\n",
        )
        .unwrap();
        std::fs::write(
            base.join("toolchains/stm32/cmaketool.toml"),
            "name = \"stm32\"\nc_compiler = \"\"\n",
        )
        .unwrap();
        // SAFETY: ENV_LOCK 已串行化，无其他测试同时修改该变量。
        unsafe { std::env::set_var("CMAKETOOL_REPOSITORIES", &base) };

        let rules = discover_toolchains().unwrap();
        let names: Vec<String> = rules.iter().map(|(_, r)| r.name.clone()).collect();
        assert_eq!(names, vec!["arm-none-eabi", "stm32"]);

        let (_, arm) = &rules[0];
        assert_eq!(arm.system_processor.as_deref(), Some("arm"));
        assert_eq!(arm.c_flags, vec!["-mcpu=cortex-m4"]);
        let (_, stm) = &rules[1];
        assert_eq!(stm.c_compiler.as_deref(), Some(""));

        // SAFETY: 与 set_var 对称，测试结束清理。
        unsafe { std::env::remove_var("CMAKETOOL_REPOSITORIES") };
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn discover_system_scans_repo() {
        let _guard = ENV_LOCK.lock().unwrap();
        let base = std::env::temp_dir().join("cmt-system-test-repo");
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(base.join("system/OpenMP")).unwrap();
        std::fs::create_dir_all(base.join("system/Threads")).unwrap();
        std::fs::create_dir_all(base.join("system/SDL2")).unwrap();
        std::fs::create_dir_all(base.join("system/stray")).unwrap();
        std::fs::write(
            base.join("system/OpenMP/cmaketool.toml"),
            "name = \"OpenMP\"\ndescription = \"多线程并行\"\nlinks = [\"OpenMP::OpenMP_CXX\"]\nc_links = [\"OpenMP::OpenMP_C\"]\nversion_hint = \"4.5\"\n",
        )
        .unwrap();
        std::fs::write(
            base.join("system/Threads/cmaketool.toml"),
            "name = \"Threads\"\nlinks = [\"Threads::Threads\"]\n",
        )
        .unwrap();
        std::fs::write(
            base.join("system/SDL2/cmaketool.toml"),
            "name = \"SDL2\"\nlinks = [\"SDL2::SDL2\"]\n[[defines]]\nname = \"SDL_MAIN_HANDLED\"\ndescription = \"SDL 不接管 main\"\nkind = \"bool\"\ndefault = true\n[[defines]]\nname = \"SDL_ASSERT_LEVEL\"\nkind = \"string\"\nhint = \"2\"\n",
        )
        .unwrap();
        // SAFETY: ENV_LOCK 已串行化，无其他测试同时修改该变量。
        unsafe { std::env::set_var("CMAKETOOL_REPOSITORIES", &base) };

        let rules = discover_system().unwrap();
        let names: Vec<String> = rules.iter().map(|(_, r)| r.name.clone()).collect();
        assert_eq!(names, vec!["OpenMP", "SDL2", "Threads"]);

        let (_, omp) = &rules[0];
        assert_eq!(omp.links, vec!["OpenMP::OpenMP_CXX"]);
        assert_eq!(omp.c_links, vec!["OpenMP::OpenMP_C"]);
        assert_eq!(omp.version_hint.as_deref(), Some("4.5"));
        assert!(!omp.config);
        let (_, sdl) = &rules[1];
        assert_eq!(sdl.defines.len(), 2);
        assert_eq!(sdl.defines[0].name, "SDL_MAIN_HANDLED");
        assert_eq!(sdl.defines[0].kind, DefineKind::Bool);
        assert!(sdl.defines[0].default);
        assert_eq!(sdl.defines[1].name, "SDL_ASSERT_LEVEL");
        assert_eq!(sdl.defines[1].kind, DefineKind::String);
        assert_eq!(sdl.defines[1].hint.as_deref(), Some("2"));
        let (_, threads) = &rules[2];
        assert_eq!(threads.links, vec!["Threads::Threads"]);
        assert!(threads.c_links.is_empty());

        // SAFETY: 与 set_var 对称，测试结束清理。
        unsafe { std::env::remove_var("CMAKETOOL_REPOSITORIES") };
        let _ = std::fs::remove_dir_all(&base);
    }
}
