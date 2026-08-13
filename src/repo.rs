//! 中心仓库 (catalog) 基础设施：目录解析、规则发现/校验以及 custom 包注册。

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

/// 库自带宏的声明：bool 宏交互 Confirm、string 宏交互输入值。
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
    #[serde(default, skip_serializing_if = "is_false")]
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
    #[serde(default, skip_serializing_if = "is_false")]
    pub config: bool,
    /// 默认 COMPONENTS（Qt6 必须显式声明组件）
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub components: Vec<String>,
    /// 默认（CXX 工程）链接 target 列表
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub links: Vec<String>,
    /// C 工程的链接 target 列表（如 OpenMP 的 OpenMP_C），空则回退 links
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub c_links: Vec<String>,
    /// 交互式提问版本号时的默认提示（None 表示不提示）
    #[serde(default)]
    pub version_hint: Option<String>,
    /// 库自带宏：选择集成时交互提问（bool Confirm / string 输入值）
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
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
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub libs: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub defines: Vec<String>,
    /// 可交互选择的编译宏；与 prebuilt 固定注入的 `defines` 分开。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub define_options: Vec<DefineSpec>,
    #[serde(default)]
    pub url: Option<String>,
    #[serde(default)]
    pub url_sha256: Option<String>,
    #[serde(default)]
    pub min_cmake: Option<String>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub exclude_from_all: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub system: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub shallow: bool,
}

fn is_false(value: &bool) -> bool {
    !*value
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
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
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
    /// 选择集成时可配置的编译宏。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub defines: Vec<DefineSpec>,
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
    if rule.integration == CustomIntegration::FetchContent {
        return Ok(());
    }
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

/// 将本地库注册为中心仓库 custom 包。
///
/// 本地集成把 `source` 的内容复制到 `<root>/custom/<name>/src/`；
/// fetchcontent 只写规则文件。所有内容先写入同文件系统的暂存目录，校验通过后
/// 再安装；同名目标默认拒绝，`force=true` 时先备份再替换。
pub fn register_custom(source: &Path, rule: &CustomRule, force: bool) -> Result<PathBuf> {
    register_custom_in(&custom_dir(), source, rule, force)
}

/// 注册 system find_package 映射规则。
pub fn register_system(rule: &SystemRule, force: bool) -> Result<PathBuf> {
    register_system_in(&system_dir(), rule, force)
}

/// 注册 vcpkg 包规则。
pub fn register_vcpkg(rule: &VcpkgRule, force: bool) -> Result<PathBuf> {
    register_vcpkg_in(&vcpkg_dir(), rule, force)
}

/// 在进入完整注册问答前检查包名和同名冲突，最终安装时仍会再次检查以避免竞态。
pub(crate) fn check_custom_registration(name: &str, force: bool) -> Result<PathBuf> {
    check_registration_in(&custom_dir(), "custom", name, force)
}

pub(crate) fn check_system_registration(name: &str, force: bool) -> Result<PathBuf> {
    check_registration_in(&system_dir(), "system", name, force)
}

pub(crate) fn check_vcpkg_registration(name: &str, force: bool) -> Result<PathBuf> {
    check_registration_in(&vcpkg_dir(), "vcpkg", name, force)
}

fn check_registration_in(root: &Path, category: &str, name: &str, force: bool) -> Result<PathBuf> {
    validate_register_name(name)?;
    let destination = root.join(name);
    if path_exists(&destination) && !force {
        bail!(
            "中心仓库中已存在 {category} 规则 {name}: {}（如需覆盖请添加 --force）",
            destination.display()
        );
    }
    Ok(destination)
}

fn register_custom_in(
    root: &Path,
    source: &Path,
    rule: &CustomRule,
    force: bool,
) -> Result<PathBuf> {
    let destination = check_registration_in(root, "custom", &rule.name, force)?;
    std::fs::create_dir_all(root)
        .with_context(|| format!("创建 custom 仓库目录失败: {}", root.display()))?;

    let needs_source = rule.integration != CustomIntegration::FetchContent;
    let source = if needs_source {
        if !source.is_dir() {
            bail!("待注册库目录不存在或不是目录: {}", source.display());
        }
        let source = source
            .canonicalize()
            .with_context(|| format!("解析待注册库目录失败: {}", source.display()))?;
        let root = root
            .canonicalize()
            .with_context(|| format!("解析 custom 仓库目录失败: {}", root.display()))?;
        if root.starts_with(&source) {
            bail!(
                "中心仓库位于待注册目录内部，会造成递归复制: {}",
                source.display()
            );
        }
        if path_exists(&destination) && destination.canonicalize().is_ok_and(|dest| dest == source)
        {
            bail!(
                "待注册目录是中心仓库包目录本身，请改用其 src/ 子目录: {}",
                source.display()
            );
        }
        Some(source)
    } else {
        None
    };

    let staging = unique_sibling_path(root, &format!("register-{}", rule.name));
    let backup = unique_sibling_path(root, &format!("backup-{}", rule.name));
    let result = (|| -> Result<PathBuf> {
        std::fs::create_dir_all(&staging)
            .with_context(|| format!("创建注册暂存目录失败: {}", staging.display()))?;
        if let Some(source) = &source {
            copy_registration_tree(source, &staging.join("src"))?;
        }

        let rule_text = toml::to_string_pretty(rule).context("序列化 custom 包规则失败")?;
        std::fs::write(staging.join("cmaketool.toml"), rule_text)
            .with_context(|| format!("写入 custom 包规则失败: {}", staging.display()))?;
        check_rule_content(rule, &staging).map_err(anyhow::Error::msg)?;
        install_staging(&staging, &destination, &backup, "custom", &rule.name, force)?;
        Ok(destination.clone())
    })();

    if result.is_err() && staging.exists() {
        let _ = std::fs::remove_dir_all(&staging);
    }
    result
}

fn register_system_in(root: &Path, rule: &SystemRule, force: bool) -> Result<PathBuf> {
    register_rule_in(
        root,
        "system",
        &rule.name,
        rule,
        force,
        check_system_rule_content,
    )
}

fn register_vcpkg_in(root: &Path, rule: &VcpkgRule, force: bool) -> Result<PathBuf> {
    register_rule_in(
        root,
        "vcpkg",
        &rule.name,
        rule,
        force,
        check_vcpkg_rule_content,
    )
}

fn register_rule_in<T: Serialize>(
    root: &Path,
    category: &str,
    name: &str,
    rule: &T,
    force: bool,
    validate: fn(&T) -> Result<(), String>,
) -> Result<PathBuf> {
    let destination = check_registration_in(root, category, name, force)?;
    std::fs::create_dir_all(root)
        .with_context(|| format!("创建 {category} 仓库目录失败: {}", root.display()))?;
    let staging = unique_sibling_path(root, &format!("register-{category}-{name}"));
    let backup = unique_sibling_path(root, &format!("backup-{category}-{name}"));
    let result = (|| -> Result<PathBuf> {
        std::fs::create_dir_all(&staging)
            .with_context(|| format!("创建注册暂存目录失败: {}", staging.display()))?;
        let rule_text =
            toml::to_string_pretty(rule).with_context(|| format!("序列化 {category} 规则失败"))?;
        std::fs::write(staging.join("cmaketool.toml"), rule_text)
            .with_context(|| format!("写入 {category} 规则失败: {}", staging.display()))?;
        validate(rule).map_err(anyhow::Error::msg)?;
        install_staging(&staging, &destination, &backup, category, name, force)?;
        Ok(destination.clone())
    })();
    if result.is_err() && staging.exists() {
        let _ = std::fs::remove_dir_all(&staging);
    }
    result
}

fn install_staging(
    staging: &Path,
    destination: &Path,
    backup: &Path,
    category: &str,
    name: &str,
    force: bool,
) -> Result<()> {
    let had_destination = path_exists(destination);
    if had_destination && !force {
        bail!(
            "注册期间出现同名 {category} 规则 {name}: {}（未覆盖该规则）",
            destination.display()
        );
    }
    if had_destination {
        std::fs::rename(destination, backup)
            .with_context(|| format!("备份已有 {category} 规则失败: {}", destination.display()))?;
    }
    if let Err(error) = std::fs::rename(staging, destination) {
        if had_destination && let Err(restore_error) = std::fs::rename(backup, destination) {
            bail!(
                "安装 {category} 规则失败（{error}），恢复旧规则也失败（{restore_error}）；旧规则备份位于 {}",
                backup.display()
            );
        }
        return Err(error)
            .with_context(|| format!("安装 {category} 规则失败: {}", destination.display()));
    }
    if had_destination && let Err(error) = remove_path(backup) {
        eprintln!(
            "⚠ 已完成注册，但清理旧规则备份失败: {}（{error}）",
            backup.display()
        );
    }
    Ok(())
}

pub(crate) fn validate_register_name(name: &str) -> Result<()> {
    let mut chars = name.chars();
    let Some(first) = chars.next() else {
        bail!("库名不能为空");
    };
    if !first.is_ascii_alphanumeric()
        || !chars.all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '_' | '+' | '-'))
    {
        bail!("库名只能包含英文字母、数字、点、下划线、加号和减号，且必须以字母或数字开头");
    }
    Ok(())
}

fn path_exists(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok()
}

fn remove_path(path: &Path) -> std::io::Result<()> {
    let metadata = std::fs::symlink_metadata(path)?;
    if metadata.file_type().is_symlink() || metadata.is_file() {
        std::fs::remove_file(path)
    } else {
        std::fs::remove_dir_all(path)
    }
}

/// 暂存目录放在 custom/ 的同级目录，避免 discover/validate 扫描到半成品，
/// 同时保证最终 rename 不跨文件系统。
fn unique_sibling_path(root: &Path, label: &str) -> PathBuf {
    let parent = root.parent().unwrap_or(root);
    let pid = std::process::id();
    for suffix in 0u32.. {
        let path = parent.join(format!(".cmaketool-{label}-{pid}-{suffix}"));
        if !path_exists(&path) {
            return path;
        }
    }
    unreachable!()
}

fn copy_registration_tree(from: &Path, to: &Path) -> Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)
        .with_context(|| format!("读取待注册目录失败: {}", from.display()))?
    {
        let entry = entry?;
        if entry.file_name() == ".git" {
            continue;
        }
        let file_type = entry.file_type()?;
        let src = entry.path();
        let dst = to.join(entry.file_name());
        if file_type.is_symlink() {
            bail!("注册暂不支持符号链接: {}", src.display());
        } else if file_type.is_dir() {
            copy_registration_tree(&src, &dst)?;
        } else if file_type.is_file() {
            std::fs::copy(&src, &dst).with_context(|| {
                format!("复制注册文件失败: {} -> {}", src.display(), dst.display())
            })?;
        }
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
    check_vcpkg_rule_content(rule)
}

fn check_vcpkg_rule_content(rule: &VcpkgRule) -> Result<(), String> {
    for (field, value) in [
        ("port", rule.port.as_deref()),
        ("link_name", rule.link_name.as_deref()),
        ("triplet", rule.triplet.as_deref()),
        ("version", rule.version.as_deref()),
        ("version_min", rule.version_min.as_deref()),
    ] {
        if value.is_some_and(|value| value.trim().is_empty()) {
            return Err(format!("{field} 不能是空字符串"));
        }
    }
    check_non_empty_unique("features", &rule.features)?;
    check_define_specs("defines", &rule.defines)?;
    let port = rule.port.as_deref().unwrap_or(&rule.name);
    if !is_vcpkg_name(port) {
        return Err(format!("vcpkg port 必须由小写字母、数字和减号组成: {port}"));
    }
    for feature in &rule.features {
        if !is_vcpkg_name(feature) {
            return Err(format!(
                "vcpkg feature 必须由小写字母、数字和减号组成: {feature}"
            ));
        }
    }
    if rule
        .link_name
        .as_deref()
        .is_some_and(|link| link.contains("::") || link.chars().any(char::is_whitespace))
    {
        return Err("link_name 是 target 后缀，不能包含 :: 或空白字符".to_string());
    }
    if rule.triplet.as_deref().is_some_and(|triplet| {
        triplet.contains(['/', '\\']) || triplet.chars().any(char::is_whitespace)
    }) {
        return Err("triplet 不能包含路径分隔符或空白字符".to_string());
    }
    if let Some(baseline) = rule.baseline.as_deref()
        && (baseline.len() != 40 || !baseline.chars().all(|ch| ch.is_ascii_hexdigit()))
    {
        return Err("baseline 必须是 40 位十六进制 Git 提交哈希".to_string());
    }
    if rule.version_min.is_some() && rule.baseline.is_none() {
        return Err("使用 version_min 时必须同时填写 builtin-baseline".to_string());
    }
    Ok(())
}

fn is_vcpkg_name(value: &str) -> bool {
    value
        .chars()
        .next()
        .is_some_and(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit())
        && value
            .chars()
            .all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '-')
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
    check_system_rule_content(rule)
}

fn check_system_rule_content(rule: &SystemRule) -> Result<(), String> {
    check_non_empty_unique("components", &rule.components)?;
    check_non_empty_unique("links", &rule.links)?;
    check_non_empty_unique("c_links", &rule.c_links)?;
    check_define_specs("defines", &rule.defines)
}

fn check_define_specs(field: &str, defines: &[DefineSpec]) -> Result<(), String> {
    for (index, define) in defines.iter().enumerate() {
        if !is_c_identifier(&define.name) {
            return Err(format!(
                "{field}[{index}].name 不是有效的 C/C++ 宏名: {}",
                define.name
            ));
        }
        if defines[..index]
            .iter()
            .any(|previous| previous.name == define.name)
        {
            return Err(format!("{field} 中存在重复宏名: {}", define.name));
        }
        if define.kind == DefineKind::String && define.default {
            return Err(format!("string 宏 {} 不能设置 default=true", define.name));
        }
    }
    Ok(())
}

fn check_non_empty_unique(field: &str, values: &[String]) -> Result<(), String> {
    for (index, value) in values.iter().enumerate() {
        if value.trim().is_empty() {
            return Err(format!("{field} 不能包含空值"));
        }
        if values[..index].contains(value) {
            return Err(format!("{field} 包含重复值: {value}"));
        }
    }
    Ok(())
}

fn is_c_identifier(value: &str) -> bool {
    let mut chars = value.chars();
    chars
        .next()
        .is_some_and(|ch| ch == '_' || ch.is_ascii_alphabetic())
        && chars.all(|ch| ch == '_' || ch.is_ascii_alphanumeric())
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
    check_rule_content(rule, dir)
}

fn check_rule_content(rule: &CustomRule, dir: &Path) -> Result<(), String> {
    check_define_specs("define_options", &rule.define_options)?;
    for (field, value) in [
        ("subdir", rule.subdir.as_deref()),
        ("include_dir", rule.include_dir.as_deref()),
        ("lib_dir", rule.lib_dir.as_deref()),
    ] {
        if let Some(value) = value.filter(|value| !value.trim().is_empty()) {
            check_relative_rule_path(field, value)?;
        }
    }
    match rule.integration {
        CustomIntegration::FetchContent => {
            let Some(url) = rule.url.as_deref().filter(|url| !url.trim().is_empty()) else {
                return Err("fetchcontent 集成必须声明非空 url".to_string());
            };
            if looks_like_archive_url(url) {
                return Err("fetchcontent 当前只支持 Git 仓库 URL，不支持归档下载 URL".to_string());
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
                if rule.include_dir.is_none()
                    && rule.lib_dir.is_none()
                    && rule.libs.is_empty()
                    && rule.defines.is_empty()
                    && rule.define_options.is_empty()
                {
                    return Err(
                        "prebuilt 集成至少需要 include_dir、lib_dir、libs、defines 或 define_options 之一"
                            .to_string(),
                    );
                }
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
                && let Some(sub) = rule.subdir.as_deref().filter(|sub| !sub.is_empty())
                && !src.join(sub).join("CMakeLists.txt").is_file()
            {
                return Err(format!(
                    "subdir '{sub}' 缺少 CMakeLists.txt: {}",
                    src.join(sub).join("CMakeLists.txt").display()
                ));
            }
            if rule.integration == CustomIntegration::AddSubdirectory
                && rule.subdir.as_deref().is_none_or(|sub| sub.is_empty())
                && !src.join("CMakeLists.txt").is_file()
            {
                return Err(format!(
                    "包根目录缺少 CMakeLists.txt: {}",
                    src.join("CMakeLists.txt").display()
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

fn check_relative_rule_path(field: &str, value: &str) -> Result<(), String> {
    use std::path::Component;

    if value.contains('\\') {
        return Err(format!("{field} 必须使用正斜杠表示相对路径: {value}"));
    }
    let path = Path::new(value);
    if path.is_absolute()
        || path
            .components()
            .any(|component| matches!(component, Component::ParentDir | Component::RootDir))
    {
        return Err(format!("{field} 必须是包目录内的相对路径: {value}"));
    }
    Ok(())
}

fn looks_like_archive_url(url: &str) -> bool {
    let path = url
        .split(['?', '#'])
        .next()
        .unwrap_or(url)
        .to_ascii_lowercase();
    [".zip", ".tar", ".tar.gz", ".tgz", ".tar.bz2", ".tar.xz"]
        .iter()
        .any(|suffix| path.ends_with(suffix))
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

    fn register_test_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("cmt-register-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn custom_rule(name: &str, integration: CustomIntegration) -> CustomRule {
        CustomRule {
            name: name.to_string(),
            description: Some("测试库".to_string()),
            version: Some("1.0.0".to_string()),
            integration,
            target: Some(format!("{name}::{name}")),
            subdir: None,
            include_dir: None,
            lib_dir: None,
            libs: vec![],
            defines: vec![],
            define_options: vec![DefineSpec {
                name: "DEMO_OPTION".to_string(),
                description: Some("测试选项".to_string()),
                kind: DefineKind::Bool,
                default: true,
                hint: None,
            }],
            url: None,
            url_sha256: None,
            min_cmake: None,
            exclude_from_all: false,
            system: false,
            shallow: false,
        }
    }

    fn system_rule(name: &str) -> SystemRule {
        SystemRule {
            name: name.to_string(),
            description: Some("测试 system 规则".to_string()),
            config: true,
            components: vec!["Core".to_string()],
            links: vec![format!("{name}::Core")],
            c_links: vec![],
            version_hint: Some("1.0".to_string()),
            defines: vec![DefineSpec {
                name: "DEMO_ENABLED".to_string(),
                description: Some("启用功能".to_string()),
                kind: DefineKind::Bool,
                default: true,
                hint: None,
            }],
        }
    }

    fn vcpkg_rule(name: &str) -> VcpkgRule {
        VcpkgRule {
            name: name.to_string(),
            description: Some("测试 vcpkg 规则".to_string()),
            port: Some(name.to_ascii_lowercase()),
            link_name: Some("core".to_string()),
            features: vec!["unicode".to_string()],
            triplet: Some("x64-linux".to_string()),
            version: Some("1.0.0".to_string()),
            version_min: Some("1.0.0".to_string()),
            baseline: Some("a".repeat(40)),
            defines: vec![DefineSpec {
                name: "DEMO_VCPKG_OPTION".to_string(),
                description: None,
                kind: DefineKind::Bool,
                default: true,
                hint: None,
            }],
        }
    }

    #[test]
    fn register_custom_copies_source_and_writes_rule() {
        let base = register_test_dir("copy");
        let source = base.join("source");
        std::fs::create_dir_all(source.join("include/demo")).unwrap();
        std::fs::create_dir_all(source.join(".git")).unwrap();
        std::fs::write(
            source.join("CMakeLists.txt"),
            "add_library(demo INTERFACE)\n",
        )
        .unwrap();
        std::fs::write(source.join("include/demo/demo.hpp"), "#pragma once\n").unwrap();
        std::fs::write(source.join(".git/config"), "不应复制").unwrap();
        let root = base.join("repositories/custom");
        let rule = custom_rule("demo", CustomIntegration::AddSubdirectory);

        let destination = register_custom_in(&root, &source, &rule, false).unwrap();

        assert_eq!(destination, root.join("demo"));
        assert!(destination.join("src/CMakeLists.txt").is_file());
        assert!(destination.join("src/include/demo/demo.hpp").is_file());
        assert!(!destination.join("src/.git").exists());
        let loaded = CustomRule::load(&destination).unwrap();
        assert_eq!(loaded.name, "demo");
        assert_eq!(loaded.integration, CustomIntegration::AddSubdirectory);
        assert_eq!(loaded.define_options[0].name, "DEMO_OPTION");
        let rule_text = std::fs::read_to_string(destination.join("cmaketool.toml")).unwrap();
        assert!(!rule_text.contains("libs = []"));
        assert!(!rule_text.contains("shallow = false"));
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn register_fetchcontent_does_not_require_source() {
        let base = register_test_dir("fetch");
        let root = base.join("repositories/custom");
        let mut rule = custom_rule("fmt", CustomIntegration::FetchContent);
        rule.url = Some("https://github.com/fmtlib/fmt".to_string());

        let destination = register_custom_in(&root, &base.join("missing"), &rule, false).unwrap();

        assert!(destination.join("cmaketool.toml").is_file());
        assert!(!destination.join("src").exists());
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn register_custom_rejects_conflict_and_force_replaces_it() {
        let base = register_test_dir("force");
        let source = base.join("source");
        std::fs::create_dir_all(&source).unwrap();
        std::fs::write(source.join("new.txt"), "new").unwrap();
        let root = base.join("repositories/custom");
        let destination = root.join("demo");
        std::fs::create_dir_all(&destination).unwrap();
        std::fs::write(destination.join("old.txt"), "old").unwrap();
        let mut rule = custom_rule("demo", CustomIntegration::Prebuilt);
        rule.libs = vec!["demo".to_string()];

        assert!(register_custom_in(&root, &source, &rule, false).is_err());
        assert!(destination.join("old.txt").is_file());

        register_custom_in(&root, &source, &rule, true).unwrap();
        assert!(!destination.join("old.txt").exists());
        assert!(destination.join("src/new.txt").is_file());
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn register_custom_validation_failure_leaves_no_package() {
        let base = register_test_dir("invalid");
        let source = base.join("source");
        std::fs::create_dir_all(&source).unwrap();
        let root = base.join("repositories/custom");
        let mut rule = custom_rule("demo", CustomIntegration::Prebuilt);
        rule.include_dir = Some("missing-include".to_string());

        assert!(register_custom_in(&root, &source, &rule, false).is_err());
        assert!(!root.join("demo").exists());
        assert!(validate_register_name("../demo").is_err());
        assert!(validate_register_name("演示库").is_err());
        assert!(check_relative_rule_path("include_dir", "../outside").is_err());
        assert!(check_relative_rule_path("include_dir", "/outside").is_err());
        assert!(looks_like_archive_url(
            "https://example.com/demo.tar.gz?download=1"
        ));
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn fetchcontent_custom_does_not_copy_src_into_project() {
        let base = register_test_dir("fetch-copy");
        let source = base.join("repository-package");
        std::fs::create_dir_all(&source).unwrap();
        let mut rule = custom_rule("fmt", CustomIntegration::FetchContent);
        rule.url = Some("https://github.com/fmtlib/fmt".to_string());

        copy_into_project(&rule, &source, &base.join("project")).unwrap();

        assert!(!base.join("project/third_party/fmt").exists());
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn register_custom_rejects_repository_inside_source() {
        let base = register_test_dir("recursive");
        let source = base.join("source");
        std::fs::create_dir_all(&source).unwrap();
        let root = source.join("repositories/custom");
        let rule = custom_rule("demo", CustomIntegration::AddSubdirectory);

        assert!(register_custom_in(&root, &source, &rule, false).is_err());
        assert!(!root.join("demo").exists());
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn register_system_writes_loadable_rule() {
        let base = register_test_dir("system-rule");
        let root = base.join("repositories/system");
        let rule = system_rule("DemoSystem");

        let destination = register_system_in(&root, &rule, false).unwrap();

        let loaded = SystemRule::load(&destination).unwrap();
        assert_eq!(loaded.name, "DemoSystem");
        assert_eq!(loaded.links, vec!["DemoSystem::Core"]);
        assert_eq!(loaded.defines.len(), 1);
        assert!(loaded.defines[0].default);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn register_vcpkg_writes_loadable_rule() {
        let base = register_test_dir("vcpkg-rule");
        let root = base.join("repositories/vcpkg");
        let rule = vcpkg_rule("DemoVcpkg");

        let destination = register_vcpkg_in(&root, &rule, false).unwrap();

        let loaded = VcpkgRule::load(&destination).unwrap();
        assert_eq!(loaded.name, "DemoVcpkg");
        assert_eq!(loaded.port.as_deref(), Some("demovcpkg"));
        assert_eq!(loaded.features, vec!["unicode"]);
        assert_eq!(loaded.defines[0].name, "DEMO_VCPKG_OPTION");
        assert_eq!(loaded.baseline.as_deref(), Some("a".repeat(40).as_str()));
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn register_system_and_vcpkg_reject_invalid_content() {
        let base = register_test_dir("mapped-invalid");
        let mut system = system_rule("DemoSystem");
        system.defines[0].name = "NOT-A-MACRO".to_string();
        let system_root = base.join("repositories/system");
        assert!(register_system_in(&system_root, &system, false).is_err());
        assert!(!system_root.join("DemoSystem").exists());

        let mut vcpkg = vcpkg_rule("DemoVcpkg");
        vcpkg.baseline = Some("invalid".to_string());
        let vcpkg_root = base.join("repositories/vcpkg");
        assert!(register_vcpkg_in(&vcpkg_root, &vcpkg, false).is_err());
        assert!(!vcpkg_root.join("DemoVcpkg").exists());
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn register_system_and_vcpkg_conflict_and_force_replace() {
        let base = register_test_dir("mapped-force");

        let system_root = base.join("repositories/system");
        let mut system = system_rule("DemoSystem");
        register_system_in(&system_root, &system, false).unwrap();
        system.description = Some("新 system 规则".to_string());
        assert!(register_system_in(&system_root, &system, false).is_err());
        register_system_in(&system_root, &system, true).unwrap();
        assert_eq!(
            SystemRule::load(&system_root.join("DemoSystem"))
                .unwrap()
                .description
                .as_deref(),
            Some("新 system 规则")
        );

        let vcpkg_root = base.join("repositories/vcpkg");
        let mut vcpkg = vcpkg_rule("DemoVcpkg");
        register_vcpkg_in(&vcpkg_root, &vcpkg, false).unwrap();
        vcpkg.description = Some("新 vcpkg 规则".to_string());
        assert!(register_vcpkg_in(&vcpkg_root, &vcpkg, false).is_err());
        register_vcpkg_in(&vcpkg_root, &vcpkg, true).unwrap();
        assert_eq!(
            VcpkgRule::load(&vcpkg_root.join("DemoVcpkg"))
                .unwrap()
                .description
                .as_deref(),
            Some("新 vcpkg 规则")
        );

        let _ = std::fs::remove_dir_all(&base);
    }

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
