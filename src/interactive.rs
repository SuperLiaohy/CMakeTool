use anyhow::{Context, Result};
use dialoguer::{Confirm, Input, MultiSelect, Select};
use std::path::Path;

use crate::config::{
    Config, Package, PkgSource, Project, Target, TargetKind, TestSpec, Toolchain,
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

    let pkg_choices = ["OpenMP", "Threads", "ZLIB", "Boost"];
    let existing_pkgs: Vec<&str> = ex
        .map(|c| c.packages.iter().map(|p| p.name.as_str()).collect())
        .unwrap_or_default();
    let pkg_defaults: Vec<bool> = pkg_choices
        .iter()
        .map(|p| existing_pkgs.contains(p))
        .collect();
    let pkg_idx = MultiSelect::new()
        .with_prompt("find_package 依赖（可回车跳过）")
        .items(&pkg_choices)
        .defaults(&pkg_defaults)
        .interact()?;
    let packages: Vec<Package> = pkg_idx
        .iter()
        .map(|&i| existing_package(ex, pkg_choices[i]))
        .collect();

    let tests = Confirm::new()
        .with_prompt("启用 CTest 测试")
        .default(ex.map(|c| !c.tests.is_empty()).unwrap_or(false))
        .interact()?;

    let packaging = Confirm::new()
        .with_prompt("启用 CPack 打包")
        .default(ex.map(|c| c.project.packaging).unwrap_or(false))
        .interact()?;

    let mod_choices = ["warnings", "deps", "utils", "toolchain"];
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
    let modules: Vec<String> = mod_idx
        .iter()
        .map(|&i| mod_choices[i].to_string())
        .collect();

    let toolchain = if modules.iter().any(|m| m == "toolchain") {
        let old = ex.and_then(|c| c.toolchain.clone()).unwrap_or_default();
        let tc_name: String = Input::new()
            .with_prompt("工具链名称（如 arm-none-eabi）")
            .default(old.name)
            .interact_text()?;
        let sys_choices = ["Generic", "Linux", "Windows", "Android", "Darwin"];
        let sys_default = sys_choices
            .iter()
            .position(|&s| s == old.system_name)
            .unwrap_or(0);
        let sys_idx = Select::new()
            .with_prompt("目标系统")
            .default(sys_default)
            .items(&sys_choices)
            .interact()?;
        let system_name = sys_choices[sys_idx].to_string();
        let proc_default = old
            .system_processor
            .clone()
            .unwrap_or_else(|| tc_name.split('-').next().unwrap_or("generic").to_string());
        let system_processor: String = Input::new()
            .with_prompt("处理器架构")
            .default(proc_default)
            .interact_text()?;
        Some(Toolchain {
            name: tc_name,
            system_name,
            system_processor: Some(system_processor),
            c_compiler: old.c_compiler,
            cxx_compiler: old.cxx_compiler,
            sysroot: old.sysroot,
            c_flags: old.c_flags,
            cxx_flags: old.cxx_flags,
            linker_flags: old.linker_flags,
        })
    } else {
        None
    };

    let target = Target {
        name: tname,
        kind,
        sources,
        headers: vec![],
        includes: vec![],
        defines: vec![],
        link_libs: vec![],
        link_packages: vec![],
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

    let toml_path = output.join(".cmaketool").join("project.toml");
    std::fs::create_dir_all(toml_path.parent().unwrap())?;
    let content = format!(
        "# Generated by cmaketool\n{}",
        toml::to_string_pretty(&cfg).context("序列化配置失败")?
    );
    std::fs::write(&toml_path, content)?;
    println!("  ✓ {}", toml_path.display());

    crate::generate::run(&cfg, output)
}

fn load_existing(output: &Path) -> Result<Option<Config>> {
    let path = output.join(".cmaketool").join("project.toml");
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

fn existing_package(ex: Option<&Config>, name: &str) -> Package {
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
