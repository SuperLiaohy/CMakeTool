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

    let packages = select_packages(output)?;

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
/// 依赖类别选择循环（custom / vcpkg / system），从空选择开始收集新包。
/// 供 init 与 deps 子命令复用；deps 子命令下只添加不预选。
pub(crate) fn select_packages(output: &Path) -> Result<Vec<Package>> {
    let mut packages: Vec<Package> = Vec::new();
    let cat_labels = ["custom 手动库", "vcpkg 包管理器", "system find_package", "完成"];
    loop {
        let cat = Select::new()
            .with_prompt("依赖类别（可多次进入补充，选择完成后回车）")
            .default(0)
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
                let defaults: Vec<bool> = rules.iter().map(|_| false).collect();
                let sel_idx = MultiSelect::new()
                    .with_prompt("选择 custom 包（空格多选，回车确认）")
                    .items(&items)
                    .defaults(&defaults)
                    .interact()?;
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
                let defaults: Vec<bool> = rules.iter().map(|_| false).collect();
                let sel_idx = MultiSelect::new()
                    .with_prompt("选择 vcpkg 包（空格多选，回车确认）")
                    .items(&items)
                    .defaults(&defaults)
                    .interact()?;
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
                let defaults: Vec<bool> = pkg_choices.iter().map(|_| false).collect();
                let pkg_idx = MultiSelect::new()
                    .with_prompt("find_package 依赖（可回车跳过）")
                    .items(&pkg_choices)
                    .defaults(&defaults)
                    .interact()?;
                for &i in &pkg_idx {
                    let name = pkg_choices[i];
                    if !packages.iter().any(|p| p.name == name) {
                        packages.push(default_system_package(name));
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
        let presets_path = output.join("CMakePresets.json");
        let has_vcpkg_hint = if presets_path.exists() {
            std::fs::read_to_string(&presets_path)
                .map(|s| s.contains("VCPKG_ROOT"))
                .unwrap_or(false)
        } else {
            false
        };
        if !has_vcpkg_hint {
            println!("提示: 新增了 vcpkg 依赖，请重新运行 cmaketool init 以启用 vcpkg 工具链");
        }
    }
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

/// 把新包追加到 cmake/deps.cmake（守卫内 + endfunction 前两锚点插入）。
/// deps.cmake 不存在时全量创建并给 CMakeLists 打钩子。
fn append_deps_block(output: &Path, new_pkgs: &[Package]) -> Result<()> {
    let deps_path = output.join("cmake").join("deps.cmake");
    if !deps_path.exists() {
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
        body.push_str(&crate::modules::render_deps_target_block(new_pkgs));
        body.push_str("endfunction()\n");
        std::fs::create_dir_all(deps_path.parent().unwrap())?;
        std::fs::write(
            &deps_path,
            format!(
                "{}\n{body}{}",
                crate::generate::REGION_BEGIN,
                crate::generate::REGION_END
            ),
        )?;
        println!("  ✓ {}", deps_path.display());
        ensure_cmakelists_hook(output)?;
        return Ok(());
    }

    let text = std::fs::read_to_string(&deps_path)?;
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
    let fi = lines
        .iter()
        .position(|l| l.contains("endfunction"));
    let Some(fi) = fi else {
        bail!("cmake/deps.cmake 结构无法识别，请重新运行 cmaketool init 全量重建");
    };

    let globals = block_lines(&crate::modules::render_deps_globals_block(new_pkgs));
    let target = block_lines(&crate::modules::render_deps_target_block(new_pkgs));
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
        assert!(text.contains("add_subdirectory(third_party/zlib/.)"));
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
        std::fs::write(dir.join("vcpkg.json"), "{\"dependencies\":[{\"name\":\"fmt\"}]}").unwrap();

        let keys = detect_existing_deps(&dir);
        assert!(keys.contains(&"zlib".to_string()));
        assert!(keys.contains(&"fmt".to_string()));
        assert!(keys.contains(&"Threads".to_string()));
        let _ = std::fs::remove_dir_all(&dir);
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
            serde_json::from_str(&std::fs::read_to_string(dir.join("vcpkg.json")).unwrap()).unwrap();
        let deps = v["dependencies"].as_array().unwrap();
        assert_eq!(deps.len(), 2);
        assert_eq!(deps[0]["name"], "fmt");
        assert_eq!(deps[1]["name"], "boost");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
