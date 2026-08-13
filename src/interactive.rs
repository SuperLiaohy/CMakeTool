use anyhow::{Result, bail};
use dialoguer::{Confirm, Input, MultiSelect, Select};
use std::path::Path;

use crate::config::{
    Config, CustomDep, Package, PkgSource, Project, Target, TargetKind, TestSpec, Toolchain,
};

pub fn run(name_hint: Option<&str>, output: &Path) -> Result<()> {
    let name: String = match name_hint {
        Some(n) => n.to_string(),
        None => Input::new()
            .with_prompt("项目名")
            .default("cmake_project".to_string())
            .interact_text()?,
    };

    let version: String = Input::new()
        .with_prompt("版本号")
        .default("0.1.0".to_string())
        .interact_text()?;

    let lang_choices = ["C", "CXX"];
    let lang_defaults: Vec<bool> = lang_choices.iter().map(|_| false).collect();
    let lang_idx = MultiSelect::new()
        .with_prompt("语言（空格多选，回车确认）")
        .items(&lang_choices)
        .defaults(&lang_defaults)
        .interact()?;
    let mut languages: Vec<String> = lang_idx
        .iter()
        .map(|&i| lang_choices[i].to_string())
        .collect();
    if languages.is_empty() {
        languages.push("CXX".to_string());
    }

    let std_choices = ["无", "c++11", "c++14", "c++17", "c++20", "c++23"];
    let std_idx = Select::new()
        .with_prompt("C++ 标准")
        .default(3)
        .items(&std_choices)
        .interact()?;
    let std = (std_idx != 0).then(|| std_choices[std_idx].to_string());

    let type_choices = ["executable", "static", "shared"];
    let t_idx = Select::new()
        .with_prompt("目标类型")
        .default(0)
        .items(&type_choices)
        .interact()?;
    let kind = match t_idx {
        1 => TargetKind::Static,
        2 => TargetKind::Shared,
        _ => TargetKind::Executable,
    };

    let tname: String = Input::new()
        .with_prompt("目标名")
        .default(name.clone())
        .interact_text()?;

    let default_src = match kind {
        TargetKind::Executable => "src/main.cpp",
        _ => "src/lib.cpp",
    };
    let sources: String = Input::new()
        .with_prompt("源文件（逗号分隔）")
        .default(default_src.to_string())
        .interact_text()?;
    let sources: Vec<String> = sources
        .split(',')
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();

    let packages = select_packages(output)?;

    let tests = Confirm::new()
        .with_prompt("启用 CTest 测试")
        .default(false)
        .interact()?;

    let packaging = Confirm::new()
        .with_prompt("启用 CPack 打包")
        .default(false)
        .interact()?;

    let mod_choices = ["warnings", "utils", "toolchain"];
    let mod_defaults: Vec<bool> = mod_choices.iter().map(|_| false).collect();
    let mod_idx = MultiSelect::new()
        .with_prompt("附加 cmake 模块（可回车跳过）")
        .items(&mod_choices)
        .defaults(&mod_defaults)
        .interact()?;
    let mut modules: Vec<String> = mod_idx
        .iter()
        .map(|&i| mod_choices[i].to_string())
        .collect();
    if !modules.iter().any(|m| m == "deps") {
        modules.insert(0, "deps".to_string());
    }

    let toolchain = if modules.iter().any(|m| m == "toolchain") {
        let rules = crate::repo::discover_toolchains()?;
        if rules.is_empty() {
            println!("中心仓库中没有工具链模板，可用环境变量 CMAKETOOL_REPOSITORIES 指定仓库位置");
            None
        } else {
            let mut items: Vec<String> = rules
                .iter()
                .map(|(_, r)| match r.description.as_deref() {
                    Some(d) if !d.is_empty() => format!("{} ({d})", r.name),
                    _ => r.name.clone(),
                })
                .collect();
            let skip_idx = items.len();
            items.push("跳过，不配置工具链".to_string());
            let sel = Select::new()
                .with_prompt("选择工具链模板")
                .default(skip_idx)
                .items(&items)
                .interact()?;
            (sel < skip_idx).then(|| toolchain_from_rule(&rules[sel].1))
        }
    } else {
        None
    };
    if toolchain.is_none() {
        modules.retain(|m| m != "toolchain");
    }

    let target = Target {
        name: tname,
        kind,
        sources,
        headers: vec![],
        includes: vec![],
        defines: vec![],
        link_libs: vec![],
        link_packages: packages
            .iter()
            .filter(|p| matches!(p.source, PkgSource::Custom | PkgSource::Vcpkg))
            .map(|p| p.name.clone())
            .collect(),
    };

    let mut cfg = Config {
        project: Project {
            name,
            version,
            cmake_minimum_required: "3.20".to_string(),
            languages,
            description: None,
            std,
            modules,
            packaging,
        },
        targets: vec![target],
        packages,
        tests: if tests {
            vec![TestSpec {
                name: "smoke".to_string(),
                sources: vec!["tests/test.cpp".to_string()],
                link_targets: vec![],
            }]
        } else {
            vec![]
        },
        toolchain,
    };
    cfg.normalize();

    crate::generate::run(&cfg, output)
}

/// 依赖类别选择循环（custom / vcpkg / system），返回用户选中的 packages。
/// 供 init 与 deps 子命令复用；deps 子命令下只添加不预选。
/// 树形导航：类别层选择“完成”后结束（← 无动作）→ 包列表
/// （Space 勾选，→ 进入包配置，← 返回，Enter 确认）。
pub(crate) fn select_packages(output: &Path) -> Result<Vec<Package>> {
    let mut packages: Vec<Package> = Vec::new();
    let cat_labels: Vec<String> = [
        "custom 手动库",
        "vcpkg 包管理器",
        "system find_package",
        "完成",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    let mut cat_cur = 0usize;
    while let Some(cat) = crate::ui::select_one("依赖类别", &cat_labels, cat_cur)? {
        cat_cur = cat;
        match cat {
            0 => select_custom_packages(&mut packages)?,
            1 => select_vcpkg_packages(&mut packages)?,
            2 => select_system_packages(&mut packages)?,
            _ => break, // 完成
        }
    }
    copy_selected_custom_packages(output, &packages)?;
    Ok(packages)
}

fn rule_label(name: &str, description: Option<&String>) -> String {
    match description {
        Some(d) if !d.is_empty() => format!("{name} ({d})"),
        _ => name.to_string(),
    }
}

fn replace_source_packages(
    packages: &mut Vec<Package>,
    source: PkgSource,
    selected: impl IntoIterator<Item = Package>,
) {
    packages.retain(|p| p.source != source);
    packages.extend(selected);
}

fn copy_selected_custom_packages(output: &Path, packages: &[Package]) -> Result<()> {
    let selected: Vec<&Package> = packages
        .iter()
        .filter(|p| p.source == PkgSource::Custom)
        .collect();
    if selected.is_empty() {
        return Ok(());
    }
    let rules = crate::repo::discover()?;
    for package in selected {
        if let Some((dir, rule)) = rules.iter().find(|(_, rule)| rule.name == package.name) {
            crate::repo::copy_into_project(rule, dir, output)?;
        }
    }
    Ok(())
}

fn confirm_save_before_back() -> Result<bool> {
    Confirm::new()
        .with_prompt("当前选择有变化，是否保存后返回？")
        .default(true)
        .interact()
        .map_err(Into::into)
}

/// custom 包层：Space 勾选，→ 查看规则摘要并配置宏，Enter 确认选择，← 返回。
fn select_custom_packages(packages: &mut Vec<Package>) -> Result<()> {
    let rules = crate::repo::discover()?;
    if rules.is_empty() {
        println!("中心仓库中没有 custom 包，可用环境变量 CMAKETOOL_REPOSITORIES 指定仓库位置");
        return Ok(());
    }
    let items: Vec<String> = rules
        .iter()
        .map(|(_, r)| rule_label(&r.name, r.description.as_ref()))
        .collect();
    let mut configs: Vec<Option<Package>> = rules
        .iter()
        .map(|(_, rule)| {
            packages
                .iter()
                .find(|p| p.source == PkgSource::Custom && p.name == rule.name)
                .cloned()
        })
        .collect();
    let mut states: Vec<bool> = configs.iter().map(Option::is_some).collect();
    let initial_states = states.clone();
    let mut config_changed = false;
    let mut cur = 0usize;
    loop {
        match crate::ui::multi_select("选择 custom 包", &items, &mut states, &mut cur)? {
            crate::ui::ListAction::Cancel => return Ok(()),
            crate::ui::ListAction::Back => {
                let changed = states != initial_states || config_changed;
                if !changed || !confirm_save_before_back()? {
                    return Ok(());
                }
            }
            crate::ui::ListAction::Configure(i) => {
                let rule = &rules[i].1;
                let info = vec![
                    format!(
                        "集成方式: {}",
                        crate::repo::integration_str(rule.integration)
                    ),
                    format!(
                        "链接 target: {}",
                        rule.target.as_deref().unwrap_or(&rule.name)
                    ),
                    format!("版本: {}", rule.version.as_deref().unwrap_or("?")),
                ];
                crate::ui::info_screen(&rule.name, &info)?;
                let mut pkg = configs[i]
                    .clone()
                    .unwrap_or_else(|| package_from_rule(rule));
                configure_defines(&mut pkg, &rule.define_options)?;
                configs[i] = Some(pkg);
                states[i] = true;
                config_changed = true;
                continue;
            }
            crate::ui::ListAction::Confirm => {}
        }
        let selected = rules
            .iter()
            .zip(&states)
            .enumerate()
            .filter(|(_, (_, on))| **on)
            .map(|(i, ((_, rule), _))| {
                configs[i]
                    .clone()
                    .unwrap_or_else(|| package_from_rule(rule))
            })
            .collect::<Vec<_>>();
        replace_source_packages(packages, PkgSource::Custom, selected);
        return Ok(());
    }
}

/// vcpkg 包层：Space 勾选，→ 配置（REQUIRED + features + 宏），Enter 确认添加，← 返回。
fn select_vcpkg_packages(packages: &mut Vec<Package>) -> Result<()> {
    let rules = crate::repo::discover_vcpkg()?;
    if rules.is_empty() {
        println!("中心仓库中没有 vcpkg 包，可用环境变量 CMAKETOOL_REPOSITORIES 指定仓库位置");
        return Ok(());
    }
    let items: Vec<String> = rules
        .iter()
        .map(|(_, r)| rule_label(&r.name, r.description.as_ref()))
        .collect();
    let mut configs: Vec<Option<Package>> = rules
        .iter()
        .map(|(_, rule)| {
            packages
                .iter()
                .find(|p| p.source == PkgSource::Vcpkg && p.name == rule.name)
                .cloned()
        })
        .collect();
    let mut states: Vec<bool> = configs.iter().map(Option::is_some).collect();
    let initial_states = states.clone();
    let mut config_changed = false;
    let mut cur = 0usize;
    loop {
        match crate::ui::multi_select("选择 vcpkg 包", &items, &mut states, &mut cur)? {
            crate::ui::ListAction::Cancel => return Ok(()),
            crate::ui::ListAction::Back => {
                let changed = states != initial_states || config_changed;
                if !changed || !confirm_save_before_back()? {
                    return Ok(());
                }
            }
            crate::ui::ListAction::Configure(i) => {
                let rule = &rules[i].1;
                let configured = configs[i].is_some();
                let mut pkg = configs[i]
                    .clone()
                    .unwrap_or_else(|| package_from_vcpkg_rule(rule));
                pkg.required = Confirm::new()
                    .with_prompt(format!(
                        "find_package({}) 找不到时直接报错（REQUIRED）？",
                        rule.name
                    ))
                    .default(pkg.required)
                    .interact()?;
                if !rule.features.is_empty() {
                    let feat_items: Vec<String> = rule.features.clone();
                    let mut fstates: Vec<bool> = if configured {
                        feat_items
                            .iter()
                            .map(|feature| pkg.features.contains(feature))
                            .collect()
                    } else {
                        vec![true; feat_items.len()]
                    };
                    let mut fcur = 0usize;
                    loop {
                        match crate::ui::multi_select(
                            &format!("配置 {} 的 features（Space 去掉不需要的）", rule.name),
                            &feat_items,
                            &mut fstates,
                            &mut fcur,
                        )? {
                            crate::ui::ListAction::Confirm => {
                                pkg.features = feat_items
                                    .iter()
                                    .zip(&fstates)
                                    .filter(|(_, on)| **on)
                                    .map(|(f, _)| f.clone())
                                    .collect();
                                break;
                            }
                            crate::ui::ListAction::Back => break, // 保留规则默认全部 features
                            crate::ui::ListAction::Cancel => break,
                            crate::ui::ListAction::Configure(_) => {}
                        }
                    }
                }
                configure_defines(&mut pkg, &rule.defines)?;
                configs[i] = Some(pkg);
                states[i] = true;
                config_changed = true;
                continue;
            }
            crate::ui::ListAction::Confirm => {}
        }
        let selected = rules
            .iter()
            .zip(&states)
            .enumerate()
            .filter(|(_, (_, on))| **on)
            .map(|(i, ((_, rule), _))| {
                configs[i]
                    .clone()
                    .unwrap_or_else(|| package_from_vcpkg_rule(rule))
            })
            .collect::<Vec<_>>();
        replace_source_packages(packages, PkgSource::Vcpkg, selected);
        return Ok(());
    }
}

/// system 包层：Space 勾选，→ 配置（REQUIRED/版本/宏），Enter 确认添加，← 返回。
fn select_system_packages(packages: &mut Vec<Package>) -> Result<()> {
    let rules = crate::repo::discover_system()?;
    if rules.is_empty() {
        println!("中心仓库中没有 system 包，可用环境变量 CMAKETOOL_REPOSITORIES 指定仓库位置");
        return Ok(());
    }
    let items: Vec<String> = rules
        .iter()
        .map(|(_, r)| rule_label(&r.name, r.description.as_ref()))
        .collect();
    let mut configs: Vec<Option<Package>> = rules
        .iter()
        .map(|(_, rule)| {
            packages
                .iter()
                .find(|p| p.source == PkgSource::System && p.name == rule.name)
                .cloned()
        })
        .collect();
    let mut states: Vec<bool> = configs.iter().map(Option::is_some).collect();
    let initial_states = states.clone();
    let mut config_changed = false;
    let mut cur = 0usize;
    loop {
        match crate::ui::multi_select("选择 system 包", &items, &mut states, &mut cur)? {
            crate::ui::ListAction::Cancel => return Ok(()),
            crate::ui::ListAction::Back => {
                let changed = states != initial_states || config_changed;
                if !changed || !confirm_save_before_back()? {
                    return Ok(());
                }
            }
            crate::ui::ListAction::Configure(i) => {
                let current = configs[i].clone();
                configs[i] = Some(configure_system_package(&rules[i].1, current.as_ref())?);
                states[i] = true;
                config_changed = true;
                continue;
            }
            crate::ui::ListAction::Confirm => {}
        }
        let selected = rules
            .iter()
            .zip(&states)
            .enumerate()
            .filter(|(_, (_, on))| **on)
            .map(|(i, ((_, rule), _))| {
                configs[i]
                    .clone()
                    .unwrap_or_else(|| package_from_system_rule(rule))
            })
            .collect::<Vec<_>>();
        replace_source_packages(packages, PkgSource::System, selected);
        return Ok(());
    }
}

/// system 包的配置（→ 进入）：REQUIRED、最低版本、映射表声明的宏。
fn configure_system_package(
    rule: &crate::repo::SystemRule,
    current: Option<&Package>,
) -> Result<Package> {
    let mut pkg = current
        .cloned()
        .unwrap_or_else(|| package_from_system_rule(rule));
    pkg.required = Confirm::new()
        .with_prompt(format!(
            "find_package({}) 找不到时直接报错（REQUIRED）？",
            rule.name
        ))
        .default(pkg.required)
        .interact()?;
    if let Some(hint) = rule.version_hint.as_deref().filter(|h| !h.is_empty()) {
        let mut input = Input::new()
            .with_prompt(format!("{} 最低版本（回车跳过，如 {}）", rule.name, hint))
            .allow_empty(true);
        if let Some(version) = pkg.version.clone() {
            input = input.default(version);
        }
        let v: String = input.interact_text()?;
        let v = v.trim().to_string();
        if !v.is_empty() {
            pkg.version = Some(v);
        }
    }
    configure_defines(&mut pkg, &rule.defines)?;
    Ok(pkg)
}

/// 将一组规则宏应用到已有 Package，供 custom/vcpkg/system 共用。
fn configure_defines(pkg: &mut Package, specs: &[crate::repo::DefineSpec]) -> Result<()> {
    for spec in specs {
        match spec.kind {
            crate::repo::DefineKind::Bool => {
                let prompt = match spec.description.as_deref() {
                    Some(d) if !d.is_empty() => format!("定义宏 {}（{}）？", spec.name, d),
                    _ => format!("定义宏 {}？", spec.name),
                };
                let yes = Confirm::new()
                    .with_prompt(prompt)
                    .default(pkg.defines.iter().any(|d| d == &spec.name))
                    .interact()?;
                if yes {
                    if !pkg.defines.iter().any(|d| d == &spec.name) {
                        pkg.defines.push(spec.name.clone());
                    }
                } else {
                    pkg.defines.retain(|d| d != &spec.name);
                }
            }
            crate::repo::DefineKind::String => {
                let prompt = match spec.hint.as_deref() {
                    Some(h) if !h.is_empty() => {
                        format!("宏 {} 的值（回车跳过，如 {}）", spec.name, h)
                    }
                    _ => format!("宏 {} 的值（回车跳过）", spec.name),
                };
                let mut input = Input::new().with_prompt(prompt).allow_empty(true);
                if let Some(value) = pkg
                    .defines
                    .iter()
                    .find_map(|d| d.strip_prefix(&format!("{}=", spec.name)))
                {
                    input = input.default(value.to_string());
                }
                let v: String = input.interact_text()?;
                let v = v.trim().to_string();
                pkg.defines
                    .retain(|d| !d.starts_with(&format!("{}=", spec.name)));
                if !v.is_empty() {
                    pkg.defines.push(format!("{}={v}", spec.name));
                }
            }
        }
    }
    Ok(())
}

fn default_defines(specs: &[crate::repo::DefineSpec]) -> Vec<String> {
    specs
        .iter()
        .filter(|spec| spec.kind == crate::repo::DefineKind::Bool && spec.default)
        .map(|spec| spec.name.clone())
        .collect()
}

#[cfg(test)]
fn default_system_package(name: &str) -> Package {
    Package {
        name: name.to_string(),
        components: vec![],
        link_name: None,
        required: true,
        source: PkgSource::System,
        custom: None,
        port: None,
        features: vec![],
        triplet: None,
        version: None,
        config: false,
        links: vec![],
        c_links: vec![],
        defines: vec![],
        version_min: None,
        baseline: None,
    }
}

/// system 规则 → Package：find_package 名、COMPONENTS、CONFIG 与链接 target
/// 全部来自中心仓库规则表，生成侧不再硬编码。
/// 宏取规则默认值：bool 宏 default=true 时带上；string 宏留给交互输入。
pub(crate) fn package_from_system_rule(rule: &crate::repo::SystemRule) -> Package {
    Package {
        name: rule.name.clone(),
        components: rule.components.clone(),
        link_name: None,
        required: true,
        source: PkgSource::System,
        custom: None,
        port: None,
        features: vec![],
        triplet: None,
        version: None,
        config: rule.config,
        links: rule.links.clone(),
        c_links: rule.c_links.clone(),
        defines: default_defines(&rule.defines),
        version_min: None,
        baseline: None,
    }
}

pub(crate) fn package_from_vcpkg_rule(rule: &crate::repo::VcpkgRule) -> Package {
    Package {
        name: rule.name.clone(),
        components: vec![],
        link_name: rule.link_name.clone(),
        required: true,
        source: PkgSource::Vcpkg,
        custom: None,
        port: Some(rule.port.clone().unwrap_or_else(|| rule.name.clone())),
        features: rule.features.clone(),
        triplet: rule.triplet.clone(),
        version: None,
        config: false,
        links: vec![],
        c_links: vec![],
        defines: default_defines(&rule.defines),
        version_min: rule.version_min.clone(),
        baseline: rule.baseline.clone(),
    }
}

pub(crate) fn package_from_rule(rule: &crate::repo::CustomRule) -> Package {
    Package {
        name: rule.name.clone(),
        components: vec![],
        link_name: None,
        required: true,
        source: PkgSource::Custom,
        custom: Some(CustomDep {
            integration: rule.integration,
            target: rule.target.clone(),
            subdir: rule.subdir.clone(),
            include_dir: rule.include_dir.clone(),
            lib_dir: rule.lib_dir.clone(),
            libs: rule.libs.clone(),
            defines: rule.defines.clone(),
            url: rule.url.clone(),
            url_sha256: rule.url_sha256.clone(),
            version: rule.version.clone(),
            exclude_from_all: rule.exclude_from_all,
            system: rule.system,
            shallow: rule.shallow,
        }),
        port: None,
        features: vec![],
        triplet: None,
        version: None,
        config: false,
        links: vec![],
        c_links: vec![],
        defines: default_defines(&rule.define_options),
        version_min: None,
        baseline: None,
    }
}

fn toolchain_from_rule(rule: &crate::repo::ToolchainRule) -> Toolchain {
    let name = rule.name.clone();
    let system_name = rule
        .system_name
        .clone()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "Generic".to_string());
    let system_processor = rule
        .system_processor
        .clone()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| name.split('-').next().unwrap_or("generic").to_string());
    let c_compiler = rule
        .c_compiler
        .clone()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| format!("{name}-gcc"));
    let cxx_compiler = rule
        .cxx_compiler
        .clone()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| format!("{name}-g++"));
    Toolchain {
        name: name.clone(),
        system_name,
        system_processor: Some(system_processor),
        c_compiler: Some(c_compiler),
        cxx_compiler: Some(cxx_compiler),
        sysroot: rule.sysroot.clone().filter(|s| !s.is_empty()),
        c_flags: rule.c_flags.clone(),
        cxx_flags: rule.cxx_flags.clone(),
        linker_flags: rule.linker_flags.clone(),
    }
}

/// cmaketool deps 子命令：增量添加依赖（追加到 cmake/deps.cmake，不做移除、不做全量重写）。
pub fn run_deps(output: &Path) -> Result<()> {
    let cmake_path = output.join("CMakeLists.txt");
    if !cmake_path.exists() {
        bail!("未找到 {}，请先运行 cmaketool init", cmake_path.display());
    }
    // 先检测已存在依赖再选择——select_packages 会把选中的 custom 包复制到 third_party/，
    // 若后检测会把刚复制的新包误判为"已存在"。
    let existing = detect_existing_deps(output);
    let new_packages = select_packages(output)?;
    if new_packages.is_empty() {
        println!("未选择任何依赖，无改动");
        return Ok(());
    }
    let mut to_add: Vec<Package> = Vec::new();
    for p in new_packages {
        if existing.contains(&pkg_key(&p)) {
            println!("  ✓ {} 已在项目中，跳过", p.name);
        } else {
            to_add.push(p);
        }
    }
    if to_add.is_empty() {
        return Ok(());
    }
    append_deps_block(output, &to_add)?;
    merge_vcpkg_json(output, &to_add)?;
    if to_add.iter().any(|p| p.source == PkgSource::Vcpkg) {
        ensure_vcpkg_preset(output, &to_add)?;
    }
    Ok(())
}

/// 新增 vcpkg 依赖时增量更新 CMakePresets.json：给 base 预设写入 vcpkg 工具链。
/// - 已有 vcpkg 工具链则幂等跳过（cacheVariables 同值覆盖）
/// - 项目有 cmake/toolchain.cmake 时追加 VCPKG_CHAINLOAD_TOOLCHAIN_FILE
/// - 所选 vcpkg 包声明 triplet 且预设里没有时写入 VCPKG_TARGET_TRIPLET
///
/// 预设文件不存在时提示重跑 init（init 全量生成预设）。
fn ensure_vcpkg_preset(output: &Path, new_pkgs: &[Package]) -> Result<()> {
    let presets_path = output.join("CMakePresets.json");
    if !presets_path.exists() {
        println!("提示: 未找到 CMakePresets.json，请重新运行 cmaketool init 以启用 vcpkg 工具链");
        return Ok(());
    }
    let text = std::fs::read_to_string(&presets_path)?;
    let mut doc: serde_json::Value = serde_json::from_str(&text)
        .map_err(|e| anyhow::anyhow!("CMakePresets.json 解析失败: {e}"))?;
    let Some(presets) = doc["configurePresets"].as_array_mut() else {
        println!("提示: CMakePresets.json 结构无法识别，请重新运行 cmaketool init");
        return Ok(());
    };
    let Some(base) = presets.iter_mut().find(|p| p["name"] == "base") else {
        println!("提示: 未找到 base 预设，请重新运行 cmaketool init");
        return Ok(());
    };
    let vars = match base["cacheVariables"].as_object_mut() {
        Some(v) => v,
        None => {
            base["cacheVariables"] = serde_json::json!({});
            base["cacheVariables"].as_object_mut().unwrap()
        }
    };
    vars.insert(
        "CMAKE_TOOLCHAIN_FILE".to_string(),
        serde_json::json!("$env{VCPKG_ROOT}/scripts/buildsystems/vcpkg.cmake"),
    );
    if output.join("cmake").join("toolchain.cmake").exists() {
        vars.insert(
            "VCPKG_CHAINLOAD_TOOLCHAIN_FILE".to_string(),
            serde_json::json!("${sourceDir}/cmake/toolchain.cmake"),
        );
    }
    if !vars.contains_key("VCPKG_TARGET_TRIPLET")
        && let Some(t) = new_pkgs
            .iter()
            .filter(|p| p.source == PkgSource::Vcpkg)
            .find_map(|p| p.triplet.clone())
    {
        vars.insert("VCPKG_TARGET_TRIPLET".to_string(), serde_json::json!(t));
    }
    std::fs::write(
        &presets_path,
        serde_json::to_string_pretty(&doc).map_err(anyhow::Error::from)?,
    )?;
    println!("  ✓ {}", presets_path.display());
    Ok(())
}

/// 依赖 key（用于去重）：custom/system 用包名，vcpkg 用 port（缺省包名）。
fn pkg_key(p: &Package) -> String {
    match p.source {
        PkgSource::Custom | PkgSource::System => p.name.clone(),
        PkgSource::Vcpkg => p.port.clone().unwrap_or_else(|| p.name.clone()),
    }
}

/// 检测项目中已存在的依赖 key：custom 看 third_party/<name>/，vcpkg 看 vcpkg.json，system 看 deps.cmake。
fn detect_existing_deps(output: &Path) -> Vec<String> {
    let mut keys = Vec::new();
    if let Ok(rd) = std::fs::read_dir(output.join("third_party")) {
        for e in rd.flatten() {
            if let Some(n) = e.file_name().to_str().map(String::from) {
                keys.push(n);
            }
        }
    }
    let vj = output.join("vcpkg.json");
    if let Some(deps) = std::fs::read_to_string(&vj)
        .ok()
        .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
        .and_then(|v| v["dependencies"].as_array().cloned())
    {
        for d in &deps {
            if let Some(n) = d["name"].as_str() {
                keys.push(n.to_string());
            }
        }
    }
    let deps_path = output.join("cmake").join("deps.cmake");
    if let Ok(text) = std::fs::read_to_string(&deps_path) {
        let mut in_system = false;
        for line in text.split('\n') {
            if line.contains("# ---------- system ----------") {
                in_system = true;
                continue;
            }
            if in_system && (line.contains("# ----------") || line.contains("endif()")) {
                break;
            }
            if let Some(idx) = in_system.then(|| line.find("find_package(")).flatten() {
                let rest = &line[idx + "find_package(".len()..];
                let name: String = rest
                    .chars()
                    .take_while(|c| !c.is_whitespace() && *c != ')')
                    .collect();
                if !name.is_empty() {
                    keys.push(name);
                }
            }
        }
    }
    keys
}

/// 把多行块转为行列表（去掉末尾空行，供行级插入）。
fn block_lines(block: &str) -> Vec<String> {
    let mut v: Vec<String> = block.split('\n').map(String::from).collect();
    while v.last().is_some_and(|l| l.is_empty()) {
        v.pop();
    }
    v
}

/// 从 CMakeLists.txt 的 project(... LANGUAGES ...) 解析语言列表；解析不到时缺省 CXX。
fn parse_project_languages(cmake_text: &str) -> Vec<String> {
    for line in cmake_text.lines() {
        let t = line.trim();
        if !t.starts_with("project(") {
            continue;
        }
        let Some(idx) = t.find("LANGUAGES") else {
            continue;
        };
        let rest = &t[idx + "LANGUAGES".len()..];
        let langs: Vec<String> = rest
            .trim_start_matches(|c: char| !c.is_alphanumeric())
            .split(|c: char| c == ')' || c.is_whitespace())
            .filter(|s| !s.is_empty())
            .take_while(|s| *s != "NONE")
            .map(String::from)
            .collect();
        if !langs.is_empty() {
            return langs;
        }
    }
    vec!["CXX".to_string()]
}

/// 把新包追加到 cmake/deps.cmake（守卫内 + endfunction 前两锚点插入）。
/// deps.cmake 不存在时全量创建并给 CMakeLists 打钩子。
fn append_deps_block(output: &Path, new_pkgs: &[Package]) -> Result<()> {
    let deps_path = output.join("cmake").join("deps.cmake");
    if !deps_path.exists() {
        let cmake_text = std::fs::read_to_string(output.join("CMakeLists.txt")).unwrap_or_default();
        let languages = parse_project_languages(&cmake_text);
        let mut body = String::from(
            "# Generated by cmaketool — 集中管理三方依赖\n# 用法: 在 CMakeLists.txt 中为每个 target 调用 cmt_setup_deps(<target>)\n\n",
        );
        body.push_str("function(cmt_setup_deps target)\n");
        body.push_str(
            "    # 全局依赖声明（首次调用时执行，避免重复 add_subdirectory/find_package）\n",
        );
        body.push_str("    if(NOT CMT_DEPS_GLOBALS_DONE)\n");
        body.push_str(
            "        set(CMT_DEPS_GLOBALS_DONE TRUE CACHE INTERNAL \"cmaketool deps globals initialized\")\n",
        );
        body.push_str(&crate::modules::render_deps_globals_block(new_pkgs));
        body.push_str("    endif()\n\n");
        body.push_str(&crate::modules::render_deps_target_block(
            new_pkgs, &languages,
        ));
        body.push_str("endfunction()\n");
        std::fs::create_dir_all(deps_path.parent().unwrap())?;
        std::fs::write(&deps_path, body)?;
        println!("  ✓ {}", deps_path.display());
        ensure_cmakelists_hook(output)?;
        return Ok(());
    }

    let text = std::fs::read_to_string(&deps_path)?;
    let languages = parse_project_languages(
        &std::fs::read_to_string(output.join("CMakeLists.txt")).unwrap_or_default(),
    );
    let lines: Vec<String> = text.split('\n').map(String::from).collect();
    let bi = lines
        .iter()
        .position(|l| l.contains("if(NOT CMT_DEPS_GLOBALS_DONE)"));
    let Some(bi) = bi else {
        bail!("cmake/deps.cmake 结构无法识别，请重新运行 cmaketool init 全量重建");
    };
    let ei = lines[bi + 1..]
        .iter()
        .position(|l| l.contains("endif()"))
        .map(|i| bi + 1 + i);
    let Some(ei) = ei else {
        bail!("cmake/deps.cmake 结构无法识别，请重新运行 cmaketool init 全量重建");
    };
    let fi = lines.iter().position(|l| l.contains("endfunction"));
    let Some(fi) = fi else {
        bail!("cmake/deps.cmake 结构无法识别，请重新运行 cmaketool init 全量重建");
    };

    let globals = block_lines(&crate::modules::render_deps_globals_block(new_pkgs));
    let target = block_lines(&crate::modules::render_deps_target_block(
        new_pkgs, &languages,
    ));
    let mut out: Vec<String> = Vec::with_capacity(lines.len() + globals.len() + target.len());
    for (i, line) in lines.iter().enumerate() {
        if i == ei {
            out.extend(globals.iter().cloned());
        }
        if i == fi {
            out.extend(target.iter().cloned());
        }
        out.push(line.clone());
    }
    std::fs::write(&deps_path, out.join("\n"))?;
    println!("  ✓ {}", deps_path.display());
    Ok(())
}

/// fresh 场景：给 CMakeLists 插入 include(cmake/deps.cmake) 与每个 target 的 cmt_setup_deps(<name>)。
fn ensure_cmakelists_hook(output: &Path) -> Result<()> {
    let cmake_path = output.join("CMakeLists.txt");
    let text = std::fs::read_to_string(&cmake_path)?;
    let has_include = text.contains("include(cmake/deps.cmake)");
    let mut out: Vec<String> = Vec::new();
    for line in text.split('\n') {
        out.push(line.to_string());
        if !has_include && line.trim_start().starts_with("project(") {
            out.push("include(cmake/deps.cmake)".to_string());
        }
        if let Some(name) = target_name_from_line(line)
            && !name.starts_with("test_")
            && !out.iter().any(|l| l == &format!("cmt_setup_deps({name})"))
        {
            out.push(format!("cmt_setup_deps({name})"));
        }
    }
    std::fs::write(&cmake_path, out.join("\n"))?;
    println!("  ✓ {}", cmake_path.display());
    Ok(())
}

fn target_name_from_line(line: &str) -> Option<String> {
    for kw in ["add_executable(", "add_library("] {
        if let Some(idx) = line.find(kw) {
            let rest = &line[idx + kw.len()..];
            let name: String = rest
                .chars()
                .take_while(|c| !c.is_whitespace() && *c != ')')
                .collect();
            if !name.is_empty() {
                return Some(name);
            }
        }
    }
    None
}

/// 把新 vcpkg 包合并进 vcpkg.json（按 port 去重，只写 name 字段）。
fn merge_vcpkg_json(output: &Path, new_pkgs: &[Package]) -> Result<()> {
    let vcpkg_pkgs: Vec<&Package> = new_pkgs
        .iter()
        .filter(|p| p.source == PkgSource::Vcpkg)
        .collect();
    if vcpkg_pkgs.is_empty() {
        return Ok(());
    }
    let path = output.join("vcpkg.json");
    let mut doc: serde_json::Value = if path.exists() {
        serde_json::from_str(&std::fs::read_to_string(&path)?)?
    } else {
        serde_json::json!({ "dependencies": [] })
    };
    if !doc.is_object() {
        doc = serde_json::json!({ "dependencies": [] });
    }
    let deps = doc["dependencies"].as_array_mut().unwrap();
    for p in vcpkg_pkgs {
        let port = p.port.clone().unwrap_or_else(|| p.name.clone());
        if !deps.iter().any(|d| d["name"] == port) {
            deps.push(serde_json::json!({ "name": port }));
        }
    }
    std::fs::write(&path, serde_json::to_string_pretty(&doc)?)?;
    println!("  ✓ {}", path.display());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{CustomDep, CustomIntegration};
    use std::path::PathBuf;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("cmt-deps-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn sys_pkg(name: &str) -> Package {
        default_system_package(name)
    }

    fn custom_addsubdir_pkg(name: &str, target: &str) -> Package {
        Package {
            name: name.to_string(),
            components: vec![],
            link_name: None,
            required: true,
            source: PkgSource::Custom,
            custom: Some(CustomDep {
                integration: CustomIntegration::AddSubdirectory,
                target: Some(target.to_string()),
                ..Default::default()
            }),
            port: None,
            features: vec![],
            triplet: None,
            version: None,
            config: false,
            links: vec![],
            c_links: vec![],
            defines: vec![],
            version_min: None,
            baseline: None,
        }
    }

    fn vcpkg_pkg(name: &str) -> Package {
        Package {
            name: name.to_string(),
            components: vec![],
            link_name: None,
            required: true,
            source: PkgSource::Vcpkg,
            custom: None,
            port: Some(name.to_string()),
            features: vec![],
            triplet: None,
            version: None,
            config: false,
            links: vec![],
            c_links: vec![],
            defines: vec![],
            version_min: None,
            baseline: None,
        }
    }

    const SAMPLE_DEPS: &str = "\
# ===== cmaketool 自动生成区域 BEGIN =====
# Generated by cmaketool — 集中管理三方依赖
# 用法: 在 CMakeLists.txt 中为每个 target 调用 cmt_setup_deps(<target>)

function(cmt_setup_deps target)
    # 全局依赖声明（首次调用时执行，避免重复 add_subdirectory/find_package）
    if(NOT CMT_DEPS_GLOBALS_DONE)
        set(CMT_DEPS_GLOBALS_DONE TRUE CACHE INTERNAL \"cmaketool deps globals initialized\")
        # ---------- system ----------
        find_package(Threads REQUIRED)

    endif()

    # ---------- target 依赖配置 ----------
    target_include_directories(${target} PRIVATE third_party/eigen/include)
    target_link_libraries(${target} PRIVATE Threads::Threads)
endfunction()
# ===== cmaketool 自动生成区域 END =====
";

    #[test]
    fn deps_append_adds_globals_and_target() {
        let dir = temp_dir("append1");
        std::fs::create_dir_all(dir.join("cmake")).unwrap();
        std::fs::write(dir.join("cmake/deps.cmake"), SAMPLE_DEPS).unwrap();

        append_deps_block(&dir, &[custom_addsubdir_pkg("zlib", "zlibstatic")]).unwrap();

        let text = std::fs::read_to_string(dir.join("cmake/deps.cmake")).unwrap();
        assert!(text.contains("find_package(Threads REQUIRED)"));
        assert!(text.contains("add_subdirectory(third_party/zlib)"));
        assert!(text.contains("target_link_libraries(${target} PRIVATE Threads::Threads)"));
        assert!(text.contains("target_link_libraries(${target} PRIVATE zlibstatic)"));
        assert!(text.ends_with("# ===== cmaketool 自动生成区域 END =====\n"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn deps_append_fresh_creates_and_hooks() {
        let dir = temp_dir("fresh");
        let cmake = "\
# Generated by cmaketool v0.1.0

cmake_minimum_required(VERSION 3.20)
project(fresh VERSION 1.0.0 LANGUAGES CXX)

# target: fresh
add_executable(fresh src/main.cpp)

# target: test_smoke
add_executable(test_smoke tests/test.cpp)
";
        std::fs::write(dir.join("CMakeLists.txt"), cmake).unwrap();

        append_deps_block(&dir, &[sys_pkg("OpenMP")]).unwrap();

        let deps = std::fs::read_to_string(dir.join("cmake/deps.cmake")).unwrap();
        assert!(deps.contains("find_package(OpenMP REQUIRED)"));
        assert!(deps.contains("function(cmt_setup_deps target)"));

        let text = std::fs::read_to_string(dir.join("CMakeLists.txt")).unwrap();
        assert!(text.contains("include(cmake/deps.cmake)"));
        assert!(text.contains("cmt_setup_deps(fresh)"));
        assert!(!text.contains("cmt_setup_deps(test_smoke)"));
        // include 在 project 行之后
        let proj = text.find("project(fresh").unwrap();
        let inc = text.find("include(cmake/deps.cmake)").unwrap();
        assert!(proj < inc);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn deps_append_dedup() {
        let dir = temp_dir("dedup");
        std::fs::create_dir_all(dir.join("third_party/zlib")).unwrap();
        std::fs::create_dir_all(dir.join("cmake")).unwrap();
        std::fs::write(dir.join("cmake/deps.cmake"), SAMPLE_DEPS).unwrap();
        std::fs::write(
            dir.join("vcpkg.json"),
            "{\"dependencies\":[{\"name\":\"fmt\"}]}",
        )
        .unwrap();

        let keys = detect_existing_deps(&dir);
        assert!(keys.contains(&"zlib".to_string()));
        assert!(keys.contains(&"fmt".to_string()));
        assert!(keys.contains(&"Threads".to_string()));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn replace_source_packages_updates_only_current_category() {
        let mut packages = vec![
            custom_addsubdir_pkg("zlib", "zlibstatic"),
            sys_pkg("Threads"),
        ];

        replace_source_packages(
            &mut packages,
            PkgSource::Custom,
            [custom_addsubdir_pkg("eigen", "Eigen3::Eigen")],
        );

        assert_eq!(packages.len(), 2);
        assert!(
            packages
                .iter()
                .any(|p| p.source == PkgSource::Custom && p.name == "eigen")
        );
        assert!(
            packages
                .iter()
                .any(|p| p.source == PkgSource::System && p.name == "Threads")
        );
        assert!(!packages.iter().any(|p| p.name == "zlib"));
    }

    #[test]
    fn deps_append_missing_anchors_bail() {
        let dir = temp_dir("nofn");
        std::fs::create_dir_all(dir.join("cmake")).unwrap();
        std::fs::write(
            dir.join("cmake/deps.cmake"),
            "function(cmt_setup_deps target)\n    if(NOT CMT_DEPS_GLOBALS_DONE)\n",
        )
        .unwrap();
        assert!(append_deps_block(&dir, &[sys_pkg("OpenMP")]).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn merge_vcpkg_json_dedup() {
        let dir = temp_dir("vj");
        std::fs::write(
            dir.join("vcpkg.json"),
            "{\"dependencies\":[{\"name\":\"fmt\"}]}",
        )
        .unwrap();
        merge_vcpkg_json(&dir, &[vcpkg_pkg("fmt"), vcpkg_pkg("boost")]).unwrap();
        let v: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(dir.join("vcpkg.json")).unwrap())
                .unwrap();
        let deps = v["dependencies"].as_array().unwrap();
        assert_eq!(deps.len(), 2);
        assert_eq!(deps[0]["name"], "fmt");
        assert_eq!(deps[1]["name"], "boost");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn package_from_system_rule_default_defines() {
        let rule = crate::repo::SystemRule {
            name: "SDL2".to_string(),
            description: None,
            config: false,
            components: vec![],
            links: vec!["SDL2::SDL2".to_string()],
            c_links: vec![],
            version_hint: None,
            defines: vec![
                crate::repo::DefineSpec {
                    name: "SDL_MAIN_HANDLED".to_string(),
                    description: None,
                    kind: crate::repo::DefineKind::Bool,
                    default: true,
                    hint: None,
                },
                crate::repo::DefineSpec {
                    name: "SDL_ASSERT_LEVEL".to_string(),
                    description: None,
                    kind: crate::repo::DefineKind::String,
                    default: false,
                    hint: Some("2".to_string()),
                },
            ],
        };
        let pkg = package_from_system_rule(&rule);
        // bool 宏按 default 带上，string 宏留给交互输入
        assert_eq!(pkg.defines, vec!["SDL_MAIN_HANDLED".to_string()]);
    }

    #[test]
    fn default_defines_are_shared_by_all_package_sources() {
        let specs = vec![
            crate::repo::DefineSpec {
                name: "FEATURE_ON".to_string(),
                description: None,
                kind: crate::repo::DefineKind::Bool,
                default: true,
                hint: None,
            },
            crate::repo::DefineSpec {
                name: "FEATURE_OFF".to_string(),
                description: None,
                kind: crate::repo::DefineKind::Bool,
                default: false,
                hint: None,
            },
            crate::repo::DefineSpec {
                name: "FEATURE_LEVEL".to_string(),
                description: None,
                kind: crate::repo::DefineKind::String,
                default: false,
                hint: Some("2".to_string()),
            },
        ];
        assert_eq!(default_defines(&specs), vec!["FEATURE_ON"]);
    }

    #[test]
    fn ensure_vcpkg_preset_merges_base() {
        let dir = temp_dir("vpk");
        let presets = r#"{
  "version": 3,
  "configurePresets": [
    { "name": "base", "hidden": true, "binaryDir": "${sourceDir}/build", "cacheVariables": { } },
    { "name": "debug", "inherits": "base", "binaryDir": "${sourceDir}/build/debug" }
  ],
  "buildPresets": [
    { "name": "debug", "configurePreset": "debug" }
  ]
}"#;
        std::fs::write(dir.join("CMakePresets.json"), presets).unwrap();
        std::fs::create_dir_all(dir.join("cmake")).unwrap();
        std::fs::write(dir.join("cmake/toolchain.cmake"), "").unwrap();

        let mut pkg = vcpkg_pkg("fmt");
        pkg.triplet = Some("arm64-linux".to_string());
        ensure_vcpkg_preset(&dir, &[pkg]).unwrap();

        let v: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(dir.join("CMakePresets.json")).unwrap())
                .unwrap();
        assert_eq!(v["version"], 3);
        let base = v["configurePresets"]
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["name"] == "base")
            .unwrap();
        assert_eq!(
            base["cacheVariables"]["CMAKE_TOOLCHAIN_FILE"],
            "$env{VCPKG_ROOT}/scripts/buildsystems/vcpkg.cmake"
        );
        assert_eq!(
            base["cacheVariables"]["VCPKG_CHAINLOAD_TOOLCHAIN_FILE"],
            "${sourceDir}/cmake/toolchain.cmake"
        );
        assert_eq!(
            base["cacheVariables"]["VCPKG_TARGET_TRIPLET"],
            "arm64-linux"
        );
        // debug 预设保留
        assert!(
            v["configurePresets"]
                .as_array()
                .unwrap()
                .iter()
                .any(|p| p["name"] == "debug")
        );

        // 再次运行幂等（triplet 已存在时不覆盖）
        let mut pkg2 = vcpkg_pkg("boost");
        pkg2.triplet = Some("x64-linux".to_string());
        ensure_vcpkg_preset(&dir, &[pkg2]).unwrap();
        let v: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(dir.join("CMakePresets.json")).unwrap())
                .unwrap();
        let base = v["configurePresets"]
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["name"] == "base")
            .unwrap();
        assert_eq!(
            base["cacheVariables"]["VCPKG_TARGET_TRIPLET"],
            "arm64-linux"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
