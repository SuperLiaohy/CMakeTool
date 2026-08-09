//! 中心仓库 (catalog) 基础设施：数据目录解析、custom 规则文件解析与校验。

use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

use crate::config::CustomIntegration;

/// 中心仓库根目录：
/// 优先 `CMAKETOOL_LOCAL` 环境变量，否则 `dirs::data_dir()/cmaketool/local`
/// （Linux 即 ~/.local/share/cmaketool/local）。
/// 中心仓库根目录：
/// 优先 `CMAKETOOL_LOCAL` 环境变量，否则 `dirs::data_dir()/cmaketool/local`
/// （Linux 即 ~/.local/share/cmaketool/local）。
pub fn repo_root() -> PathBuf {
    std::env::var_os("CMAKETOOL_LOCAL")
        .filter(|dir| !dir.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            dirs::data_dir()
                .unwrap_or_else(|| PathBuf::from("."))
                .join("cmaketool")
                .join("local")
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
    #[serde(default, with = "integration_serde")]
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
}

/// 规则文件使用 `add_subdirectory` 等写法，config 枚举的 lowercase 序列化与之不同，
/// 这里做适配，同时兼容 `addsubdirectory`/`add-subdirectory`。
mod integration_serde {
    use serde::{de::Error, Deserialize, Deserializer, Serializer};

    use crate::config::CustomIntegration;

    pub fn deserialize<'de, D>(d: D) -> Result<CustomIntegration, D::Error>
    where
        D: Deserializer<'de>,
    {
        let s = String::deserialize(d)?;
        match s.to_lowercase().replace(['_', '-'], "").as_str() {
            "addsubdirectory" => Ok(CustomIntegration::AddSubdirectory),
            "prebuilt" => Ok(CustomIntegration::Prebuilt),
            "fetchcontent" => Ok(CustomIntegration::FetchContent),
            other => Err(D::Error::custom(format!(
                "未知 integration 值: {other}（可选: add_subdirectory | prebuilt | fetchcontent）"
            ))),
        }
    }

    pub fn serialize<S>(v: &CustomIntegration, s: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        let name = match v {
            CustomIntegration::AddSubdirectory => "add_subdirectory",
            CustomIntegration::Prebuilt => "prebuilt",
            CustomIntegration::FetchContent => "fetchcontent",
        };
        s.serialize_str(name)
    }
}

impl CustomRule {
    /// 读取 `<dir>/cmaketool.toml` 并解析为规则。
    pub fn load(dir: &Path) -> Result<CustomRule> {
        let path = dir.join("cmaketool.toml");
        let text = std::fs::read_to_string(&path)
            .with_context(|| format!("读取规则文件失败: {}", path.display()))?;
        toml::from_str(&text)
            .with_context(|| format!("解析规则文件失败: {}", path.display()))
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
}

impl VcpkgRule {
    /// 读取 `<dir>/cmaketool.toml` 并解析为规则。
    pub fn load(dir: &Path) -> Result<VcpkgRule> {
        let path = dir.join("cmaketool.toml");
        let text = std::fs::read_to_string(&path)
            .with_context(|| format!("读取规则文件失败: {}", path.display()))?;
        toml::from_str(&text)
            .with_context(|| format!("解析规则文件失败: {}", path.display()))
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
        toml::from_str(&text)
            .with_context(|| format!("解析规则文件失败: {}", path.display()))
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
        println!("⚠ {}: 规则 name 与目录名不一致（{}）", rule.name, dir_name(dir));
    }
    Ok(())
}

/// 单条工具链模板校验：name 非空（否则失败），name 与目录名不一致时告警。
fn check_toolchain_rule(rule: &ToolchainRule, dir: &Path) -> Result<(), String> {
    if rule.name.trim().is_empty() {
        return Err("name 不能为空".to_string());
    }
    if rule.name != dir_name(dir) {
        println!("⚠ {}: 规则 name 与目录名不一致（{}）", rule.name, dir_name(dir));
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
        }
    }
    Ok(())
}

/// list-custom 命令主体。
pub fn list_custom() -> Result<()> {
    let rules = discover()?;
    if rules.is_empty() {
        println!("中心仓库中暂无 custom 包。");
        println!("仓库目录: {}", custom_dir().display());
        println!("可通过环境变量 CMAKETOOL_LOCAL 指定其他仓库根目录，");
        println!("例如: CMAKETOOL_LOCAL=/path/to/repo cmaketool list-custom");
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

fn integration_str(i: CustomIntegration) -> &'static str {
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
        std::fs::write(base.join("vcpkg/boost/cmaketool.toml"), "name = \"boost\"\n").unwrap();
        // SAFETY: ENV_LOCK 已串行化，无其他测试同时修改该变量。
        unsafe { std::env::set_var("CMAKETOOL_LOCAL", &base) };

        let rules = discover_vcpkg().unwrap();
        let names: Vec<String> = rules.iter().map(|(_, r)| r.name.clone()).collect();
        assert_eq!(names, vec!["boost", "fmt"]);

        let (_, fmt) = &rules[1];
        assert_eq!(fmt.port.as_deref(), Some("fmt"));
        assert_eq!(fmt.features, vec!["unicode"]);
        assert_eq!(fmt.triplet.as_deref(), Some("x64-linux"));

        // SAFETY: 与 set_var 对称，测试结束清理。
        unsafe { std::env::remove_var("CMAKETOOL_LOCAL") };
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
        unsafe { std::env::set_var("CMAKETOOL_LOCAL", &base) };

        let rules = discover_toolchains().unwrap();
        let names: Vec<String> = rules.iter().map(|(_, r)| r.name.clone()).collect();
        assert_eq!(names, vec!["arm-none-eabi", "stm32"]);

        let (_, arm) = &rules[0];
        assert_eq!(arm.system_processor.as_deref(), Some("arm"));
        assert_eq!(arm.c_flags, vec!["-mcpu=cortex-m4"]);
        let (_, stm) = &rules[1];
        assert_eq!(stm.c_compiler.as_deref(), Some(""));

        // SAFETY: 与 set_var 对称，测试结束清理。
        unsafe { std::env::remove_var("CMAKETOOL_LOCAL") };
        let _ = std::fs::remove_dir_all(&base);
    }
}
