//! `cmaketool register custom|system|vcpkg` 的交互注册流程。

use anyhow::{Context, Result, bail};
use dialoguer::{Confirm, Input, Select};
use std::path::{Path, PathBuf};

use crate::config::CustomIntegration;
use crate::repo::{CustomRule, DefineKind, DefineSpec, SystemRule, VcpkgRule};

pub fn run_custom(source: &Path, force: bool) -> Result<()> {
    let source = absolute_path(source)?;
    let default_name = source
        .file_name()
        .and_then(|name| name.to_str())
        .filter(|name| !name.is_empty())
        .unwrap_or("library")
        .to_string();

    let name = input_name("库名", Some(default_name))?;
    crate::repo::check_custom_registration(&name, force)?;

    let integrations = ["add_subdirectory", "prebuilt", "fetchcontent"];
    let integration_idx = Select::new()
        .with_prompt("集成方式")
        .items(&integrations)
        .default(0)
        .interact()?;
    let integration = match integration_idx {
        1 => CustomIntegration::Prebuilt,
        2 => CustomIntegration::FetchContent,
        _ => CustomIntegration::AddSubdirectory,
    };

    if integration != CustomIntegration::FetchContent && !source.is_dir() {
        bail!("待注册库目录不存在或不是目录: {}", source.display());
    }

    let description = input_optional("描述（可留空）")?;
    let version = input_optional("版本号（可留空）")?;

    let mut rule = CustomRule {
        name,
        description,
        version,
        integration,
        target: None,
        subdir: None,
        include_dir: None,
        lib_dir: None,
        libs: vec![],
        defines: vec![],
        define_options: vec![],
        url: None,
        url_sha256: None,
        min_cmake: None,
        exclude_from_all: false,
        system: false,
        shallow: false,
    };

    match integration {
        CustomIntegration::AddSubdirectory => {
            rule.target = input_optional("链接 target（可留空，缺省使用库名）")?;
            rule.subdir = input_optional("CMake 子目录（可留空，缺省为 .）")?;
            rule.exclude_from_all = Confirm::new()
                .with_prompt("从默认 ALL 目标中排除第三方库？")
                .default(true)
                .interact()?;
        }
        CustomIntegration::Prebuilt => {
            rule.include_dir = input_optional("头文件目录（相对待注册目录，可留空）")?;
            rule.lib_dir = input_optional("库文件目录（相对待注册目录，可留空）")?;
            rule.libs = input_list("链接库名（逗号分隔，可留空）")?;
            rule.defines = input_list("编译宏（逗号分隔，可留空）")?;
        }
        CustomIntegration::FetchContent => {
            rule.target = input_optional("链接 target（可留空，缺省使用库名）")?;
            rule.url = Some(input_required("Git 仓库 URL")?);
            rule.subdir = input_optional("SOURCE_SUBDIR（可留空）")?;
            rule.shallow = Confirm::new()
                .with_prompt("启用浅克隆？")
                .default(true)
                .interact()?;
        }
    }
    rule.define_options = input_defines()?;

    let destination = crate::repo::register_custom(&source, &rule, force)?;
    println!("✓ 已注册 {}", rule.name);
    println!("  {}", destination.display());
    Ok(())
}

pub fn run_system(force: bool) -> Result<()> {
    let name = input_name("find_package 包名", None)?;
    crate::repo::check_system_registration(&name, force)?;

    let description = input_optional("描述（可留空）")?;
    let version_hint = input_optional("最低版本输入提示（可留空，如 4.5）")?;
    let config = Confirm::new()
        .with_prompt("使用 find_package CONFIG 模式？")
        .default(false)
        .interact()?;
    let components = input_list("默认 COMPONENTS（逗号分隔，可留空）")?;
    let links = input_list("CXX 链接 targets（逗号分隔，可留空）")?;
    if links.is_empty() {
        println!("提示: 未声明 links，将回退链接 {name}::{name}");
    }
    let c_links = input_list("C 链接 targets（逗号分隔，可留空，缺省沿用 CXX）")?;
    let defines = input_defines()?;

    let rule = SystemRule {
        name,
        description,
        config,
        components,
        links,
        c_links,
        version_hint,
        defines,
    };
    let destination = crate::repo::register_system(&rule, force)?;
    println!("✓ 已注册 system 规则 {}", rule.name);
    println!("  {}", destination.display());
    Ok(())
}

pub fn run_vcpkg(force: bool) -> Result<()> {
    let name = input_name("包名", None)?;
    crate::repo::check_vcpkg_registration(&name, force)?;

    let rule = VcpkgRule {
        name,
        description: input_optional("描述（可留空）")?,
        port: input_optional("vcpkg port（可留空，缺省使用包名）")?,
        link_name: input_optional("链接 target 后缀（可留空，缺省使用包名）")?,
        features: input_list("默认 features（逗号分隔，可留空）")?,
        triplet: input_optional("目标 triplet（可留空）")?,
        version: input_optional("展示版本（可留空）")?,
        version_min: input_optional("manifest 最低版本 version>=（可留空）")?,
        baseline: input_optional("builtin-baseline 提交（可留空）")?,
        defines: input_defines()?,
    };
    let destination = crate::repo::register_vcpkg(&rule, force)?;
    println!("✓ 已注册 vcpkg 规则 {}", rule.name);
    println!("  {}", destination.display());
    Ok(())
}

fn input_defines() -> Result<Vec<DefineSpec>> {
    let mut defines = Vec::new();
    while Confirm::new()
        .with_prompt("添加编译宏配置？")
        .default(false)
        .interact()?
    {
        let name = loop {
            let name = input_required("宏名")?;
            if defines
                .iter()
                .any(|define: &DefineSpec| define.name == name)
            {
                println!("宏 {name} 已添加，请输入其他名称");
            } else {
                break name;
            }
        };
        let description = input_optional("宏描述（可留空）")?;
        let kinds = ["bool（定义/不定义）", "string（NAME=value）"];
        let kind_idx = Select::new()
            .with_prompt("宏类型")
            .items(&kinds)
            .default(0)
            .interact()?;
        let (kind, default, hint) = if kind_idx == 0 {
            (
                DefineKind::Bool,
                Confirm::new()
                    .with_prompt("默认启用这个宏？")
                    .default(false)
                    .interact()?,
                None,
            )
        } else {
            (
                DefineKind::String,
                false,
                input_optional("值输入提示（可留空，如 info）")?,
            )
        };
        defines.push(DefineSpec {
            name,
            description,
            kind,
            default,
            hint,
        });
    }
    Ok(defines)
}

fn absolute_path(path: &Path) -> Result<PathBuf> {
    if path.is_absolute() {
        Ok(path.to_path_buf())
    } else {
        Ok(std::env::current_dir()
            .context("获取当前目录失败")?
            .join(path))
    }
}

fn input_name(prompt: &str, default: Option<String>) -> Result<String> {
    let mut input = Input::new()
        .with_prompt(prompt)
        .validate_with(|value: &String| {
            crate::repo::validate_register_name(value.trim()).map_err(|error| error.to_string())
        });
    if let Some(default) = default {
        input = input.default(default);
    }
    Ok(input.interact_text()?.trim().to_string())
}

fn input_optional(prompt: &str) -> Result<Option<String>> {
    let value: String = Input::new()
        .with_prompt(prompt)
        .allow_empty(true)
        .interact_text()?;
    Ok(non_empty(value))
}

fn input_required(prompt: &str) -> Result<String> {
    let value: String = Input::new()
        .with_prompt(prompt)
        .validate_with(|value: &String| {
            if value.trim().is_empty() {
                Err("此项不能为空")
            } else {
                Ok(())
            }
        })
        .interact_text()?;
    let value = value.trim().to_string();
    Ok(value)
}

fn input_list(prompt: &str) -> Result<Vec<String>> {
    let value: String = Input::new()
        .with_prompt(prompt)
        .allow_empty(true)
        .interact_text()?;
    let mut items = Vec::new();
    for item in value
        .split(',')
        .map(str::trim)
        .filter(|item| !item.is_empty())
    {
        if !items.iter().any(|existing| existing == item) {
            items.push(item.to_string());
        }
    }
    Ok(items)
}

fn non_empty(value: String) -> Option<String> {
    let value = value.trim().to_string();
    (!value.is_empty()).then_some(value)
}
