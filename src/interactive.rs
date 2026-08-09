use anyhow::{Context, Result, bail};
use dialoguer::{Confirm, Input, MultiSelect, Select};
use std::path::Path;

use crate::config::{
    Config, CustomDep, Package, PkgSource, Project, Target, TargetKind, TestSpec, Toolchain,
};

pub fn run(name_hint: Option<&str>, output: &Path, reset: bool) -> Result<()> {
    let existing = if reset { None } else { load_existing(output)? };
    let ex = existing.as_ref();

    let name: String = match name_hint {
        Some(n) => n.to_string(),
        None => Input::new()
            .with_prompt("项目名")
            .default(
                ex.map(|c| c.project.name.clone())
                    .unwrap_or_else(|| "cmake_project".to_string()),
            )
            .interact_text()?,
    };

    let version: String = Input::new()
        .with_prompt("版本号")
        .default(
            ex.map(|c| c.project.version.clone())
                .unwrap_or_else(|| "0.1.0".to_string()),
        )
        .interact_text()?;

    let lang_choices = ["C", "CXX"];
    let existing_langs: Vec<&str> = ex
        .map(|c| c.project.languages.iter().map(|s| s.as_str()).collect())
        .unwrap_or_default();
    let lang_defaults: Vec<bool> = lang_choices
        .iter()
        .map(|l| existing_langs.contains(l))
        .collect();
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
    let existing_std = ex.and_then(|c| c.project.std.clone());
    let std_default = existing_std
        .as_deref()
        .and_then(|s| std_choices.iter().position(|&c| c == s))
        .unwrap_or(3);
    let std_idx = Select::new()
        .with_prompt("C++ 标准")
        .default(std_default)
        .items(&std_choices)
        .interact()?;
    let std = (std_idx != 0).then(|| std_choices[std_idx].to_string());

    let type_choices = ["executable", "static", "shared"];
    let existing_kind = ex.and_then(|c| c.targets.first()).map(|t| t.kind);
    let type_default = match existing_kind {
        Some(TargetKind::Executable) | None => 0,
        Some(TargetKind::Static) => 1,
        Some(TargetKind::Shared) => 2,
    };
    let t_idx = Select::new()
        .with_prompt("目标类型")
        .default(type_default)
        .items(&type_choices)
        .interact()?;
    let kind = match t_idx {
        1 => TargetKind::Static,
        2 => TargetKind::Shared,
        _ => TargetKind::Executable,
    };

    let tname: String = Input::new()
        .with_prompt("目标名")
        .default(
            ex.and_then(|c| c.targets.first())
                .map(|t| t.name.clone())
                .unwrap_or_else(|| name.clone()),
        )
        .interact_text()?;

    let default_src = match kind {
        TargetKind::Executable => "src/main.cpp",
        _ => "src/lib.cpp",
    };
    let existing_src = ex
        .and_then(|c| c.targets.first())
        .map(|t| t.sources.join(", "));
    let sources: String = Input::new()
        .with_prompt("源文件（逗号分隔）")
        .default(existing_src.unwrap_or_else(|| default_src.to_string()))
        .interact_text()?;
    let sources: Vec<String> = sources
        .split(',')
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();

    let packages = select_packages(ex, output)?;

    let tests = Confirm::new()
        .with_prompt("启用 CTest 测试")
        .default(ex.map(|c| !c.tests.is_empty()).unwrap_or(false))
        .interact()?;

    let packaging = Confirm::new()
        .with_prompt("启用 CPack 打包")
        .default(ex.map(|c| c.project.packaging).unwrap_or(false))
        .interact()?;

    let mod_choices = ["warnings", "utils", "toolchain"];
    let existing_mods: Vec<&str> = ex
        .map(|c| c.project.modules.iter().map(|s| s.as_str()).collect())
        .unwrap_or_default();
    let mod_defaults: Vec<bool> = mod_choices
        .iter()
        .map(|m| {
            existing_mods.contains(m)
                || (m == &"toolchain" && ex.and_then(|c| c.toolchain.as_ref()).is_some())
        })
        .collect();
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
            let default = ex
                .and_then(|c| c.toolchain.as_ref())
                .and_then(|t| rules.iter().position(|(_, r)| r.name == t.name))
                .unwrap_or(skip_idx);
            let sel = Select::new()
                .with_prompt("选择工具链模板")
                .default(default)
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
            cmake_minimum_required: ex
                .map(|c| c.project.cmake_minimum_required.clone())
                .unwrap_or_else(|| "3.20".to_string()),
            languages,
            description: ex.and_then(|c| c.project.description.clone()),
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

    let toml_path = output.join("project.toml");
    std::fs::create_dir_all(toml_path.parent().unwrap())?;
    let content = format!(
        "# Generated by cmaketool\n{}",
        toml::to_string_pretty(&cfg).context("序列化配置失败")?
    );
    std::fs::write(&toml_path, content)?;
    println!("  ✓ {}", toml_path.display());

    crate::generate::run(&cfg, output)
}

/// 依赖类别选择循环（custom / vcpkg / system），返回用户选中的 packages。
/// 供 init 与 deps 子命令复用。
pub(crate) fn select_packages(ex: Option<&Config>, output: &Path) -> Result<Vec<Package>> {
    let mut packages: Vec<Package> = ex.map(|c| c.packages.clone()).unwrap_or_default();
    let cat_labels = ["custom 手动库", "vcpkg 包管理器", "system find_package", "完成"];
    let cat_default = if packages.iter().any(|p| p.source == PkgSource::Custom) {
        0
    } else if packages.iter().any(|p| p.source == PkgSource::Vcpkg) {
        1
    } else if packages.iter().any(|p| p.source == PkgSource::System) {
        2
    } else {
        0
    };
    loop {
        let cat = Select::new()
            .with_prompt("依赖类别（可多次进入补充，选择完成后回车）")
            .default(cat_default)
            .items(&cat_labels)
            .interact()?;
        match cat {
            0 => {
                let rules = crate::repo::discover()?;
                if rules.is_empty() {
                    println!(
                        "中心仓库中没有 custom 包，可用环境变量 CMAKETOOL_REPOSITORIES 指定仓库位置"
                    );
                    continue;
                }
                let items: Vec<String> = rules
                    .iter()
                    .map(|(_, r)| match r.description.as_deref() {
                        Some(d) if !d.is_empty() => format!("{} ({d})", r.name),
                        _ => r.name.clone(),
                    })
                    .collect();
                let defaults: Vec<bool> = rules
                    .iter()
                    .map(|(_, r)| packages.iter().any(|p| p.name == r.name))
                    .collect();
                let sel_idx = MultiSelect::new()
                    .with_prompt("选择 custom 包（空格多选，回车确认）")
                    .items(&items)
                    .defaults(&defaults)
                    .interact()?;
                let sel_names: Vec<String> =
                    sel_idx.iter().map(|&i| rules[i].1.name.clone()).collect();
                packages.retain(|p| p.source != PkgSource::Custom || sel_names.contains(&p.name));
                for &i in &sel_idx {
                    let (dir, rule) = &rules[i];
                    if !packages.iter().any(|p| p.name == rule.name) {
                        crate::repo::copy_into_project(rule, dir, output)?;
                        packages.push(package_from_rule(rule));
                    }
                }
            }
            1 => {
                let rules = crate::repo::discover_vcpkg()?;
                if rules.is_empty() {
                    println!(
                        "中心仓库中没有 vcpkg 包，可用环境变量 CMAKETOOL_REPOSITORIES 指定仓库位置"
                    );
                    continue;
                }
                let items: Vec<String> = rules
                    .iter()
                    .map(|(_, r)| match r.description.as_deref() {
                        Some(d) if !d.is_empty() => format!("{} ({d})", r.name),
                        _ => r.name.clone(),
                    })
                    .collect();
                let defaults: Vec<bool> = rules
                    .iter()
                    .map(|(_, r)| {
                        packages
                            .iter()
                            .any(|p| p.source == PkgSource::Vcpkg && p.name == r.name)
                    })
                    .collect();
                let sel_idx = MultiSelect::new()
                    .with_prompt("选择 vcpkg 包（空格多选，回车确认）")
                    .items(&items)
                    .defaults(&defaults)
                    .interact()?;
                let sel_names: Vec<String> =
                    sel_idx.iter().map(|&i| rules[i].1.name.clone()).collect();
                packages.retain(|p| p.source != PkgSource::Vcpkg || sel_names.contains(&p.name));
                for &i in &sel_idx {
                    let rule = &rules[i].1;
                    if !packages
                        .iter()
                        .any(|p| p.source == PkgSource::Vcpkg && p.name == rule.name)
                    {
                        packages.push(package_from_vcpkg_rule(rule));
                    }
                }
            }
            2 => {
                let pkg_choices = ["OpenMP", "Threads", "ZLIB", "Boost"];
                let defaults: Vec<bool> = pkg_choices
                    .iter()
                    .map(|c| packages.iter().any(|p| p.name == *c))
                    .collect();
                let pkg_idx = MultiSelect::new()
                    .with_prompt("find_package 依赖（可回车跳过）")
                    .items(&pkg_choices)
                    .defaults(&defaults)
                    .interact()?;
                let sel: Vec<&str> = pkg_idx.iter().map(|&i| pkg_choices[i]).collect();
                packages.retain(|p| p.source != PkgSource::System || sel.contains(&p.name.as_str()));
                for name in sel {
                    if !packages.iter().any(|p| p.name == name) {
                        packages.push(existing_package(ex, name));
                    }
                }
            }
            _ => break,
        }
    }
    Ok(packages)
}

pub(crate) fn load_existing(output: &Path) -> Result<Option<Config>> {
    let path = output.join("project.toml");
    if !path.exists() {
        return Ok(None);
    }
    let text = std::fs::read_to_string(&path)?;
    match toml::from_str(&text) {
        Ok(cfg) => Ok(Some(cfg)),
        Err(e) => {
            eprintln!("警告: 读取 {} 失败，改用默认值: {e}", path.display());
            Ok(None)
        }
    }
}

pub(crate) fn existing_package(ex: Option<&Config>, name: &str) -> Package {
    ex.and_then(|c| c.packages.iter().find(|p| p.name == name))
        .cloned()
        .unwrap_or(Package {
            name: name.to_string(),
            components: vec![],
            link_name: None,
            required: true,
            source: PkgSource::System,
            custom: None,
            port: None,
            features: vec![],
            triplet: None,
        })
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
        }),
        port: None,
        features: vec![],
        triplet: None,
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

/// cmaketool deps 子命令：给已有项目添加/移除依赖（复用 init 的依赖选择流程）。
pub fn run_deps(output: &Path) -> Result<()> {
    let Some(mut cfg) = load_existing(output)? else {
        bail!(
            "未找到 {}，请先在当前目录运行 cmaketool init",
            output.join("project.toml").display()
        );
    };
    let packages = select_packages(Some(&cfg), output)?;
    cfg.packages = packages;
    let new_links: Vec<String> = cfg
        .packages
        .iter()
        .filter(|p| matches!(p.source, PkgSource::Custom | PkgSource::Vcpkg))
        .map(|p| p.name.clone())
        .collect();
    for t in &mut cfg.targets {
        t.link_packages.retain(|n| new_links.contains(n));
        for n in &new_links {
            if !t.link_packages.contains(n) {
                t.link_packages.push(n.clone());
            }
        }
    }
    if !cfg.project.modules.iter().any(|m| m == "deps") {
        cfg.project.modules.insert(0, "deps".to_string());
    }
    cfg.normalize();

    let toml_path = output.join("project.toml");
    std::fs::create_dir_all(toml_path.parent().unwrap())?;
    let content = format!(
        "# Generated by cmaketool\n{}",
        toml::to_string_pretty(&cfg).context("序列化配置失败")?
    );
    std::fs::write(&toml_path, content)?;
    println!("  ✓ {}", toml_path.display());

    crate::generate::run(&cfg, output)
}
