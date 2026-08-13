mod config;
mod generate;
mod interactive;
mod modules;
mod repo;
mod ui;

use anyhow::Result;
use clap::{Parser, Subcommand};
use std::path::PathBuf;

use crate::config::{Config, Package, PkgSource, Project, Target, TargetKind, TestSpec, Toolchain};

#[derive(Parser)]
#[command(name = "cmaketool", version, about = "CMake 文件生成器")]
struct Cli {
    #[command(subcommand)]
    cmd: Command,
}

#[derive(Subcommand)]
enum Command {
    /// 交互式创建项目（再次运行会全量覆盖已生成文件）
    Init {
        /// 输出目录
        #[arg(short, long, default_value = ".")]
        output: PathBuf,
        /// 预填项目名（跳过提问）
        #[arg(long)]
        name: Option<String>,
    },
    /// 给已有项目增量添加依赖（追加到 cmake/deps.cmake）
    Deps {
        /// 项目目录
        #[arg(short, long, default_value = ".")]
        output: PathBuf,
    },
    /// 手动参数直接生成
    New {
        /// 项目名
        #[arg(short, long)]
        name: String,
        /// 目标类型
        #[arg(short = 't', long = "type", value_enum, default_value_t = TargetKind::Executable)]
        kind: TargetKind,
        /// C++ 标准，如 c++17
        #[arg(long)]
        std: Option<String>,
        /// 源文件，可重复传入
        #[arg(long, alias = "source")]
        sources: Vec<String>,
        /// include 目录，可重复传入
        #[arg(long, alias = "include")]
        includes: Vec<String>,
        /// 宏定义（如 FOO=1），可重复传入
        #[arg(long, alias = "define")]
        defines: Vec<String>,
        /// find_package 包名，可重复传入（支持 `NAME[@版本][!]`：`!` 表示非 REQUIRED）
        #[arg(long, alias = "package")]
        packages: Vec<String>,
        /// 链接系统库，可重复传入
        #[arg(long = "link-lib")]
        link_libs: Vec<String>,
        /// 生成 CTest 测试
        #[arg(long)]
        tests: bool,
        /// 生成 CPack 打包配置
        #[arg(long)]
        packaging: bool,
        /// 附加 cmake 模块，可重复传入（warnings/deps/utils/toolchain）
        #[arg(long)]
        module: Vec<String>,
        /// 交叉编译工具链前缀（如 arm-none-eabi），自动附加 toolchain 模块
        #[arg(long)]
        toolchain: Option<String>,
        /// 输出目录
        #[arg(short, long, default_value = ".")]
        output: PathBuf,
    },
    /// 列出可用 cmake 模块
    ListModules,
    /// 列出中心仓库中的 custom 包
    ListCustom,
    /// 校验中心仓库 custom 规则
    Validate,
}

struct NewArgs {
    name: String,
    kind: TargetKind,
    std: Option<String>,
    sources: Vec<String>,
    includes: Vec<String>,
    defines: Vec<String>,
    packages: Vec<String>,
    link_libs: Vec<String>,
    tests: bool,
    packaging: bool,
    modules: Vec<String>,
    toolchain: Option<String>,
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    match cli.cmd {
        Command::Init { output, name } => interactive::run(name.as_deref(), &output),
        Command::Deps { output } => interactive::run_deps(&output),
        Command::New {
            name,
            kind,
            std,
            sources,
            includes,
            defines,
            packages,
            link_libs,
            tests,
            packaging,
            module,
            toolchain,
            output,
        } => {
            let cfg = manual_config(NewArgs {
                name,
                kind,
                std,
                sources,
                includes,
                defines,
                packages,
                link_libs,
                tests,
                packaging,
                modules: module,
                toolchain,
            });
            generate::run(&cfg, &output)
        }
        Command::ListModules => {
            for m in generate::KNOWN_MODULES {
                println!("{m:<10} {}", module_desc(m));
            }
            Ok(())
        }
        Command::ListCustom => repo::list_custom(),
        Command::Validate => repo::validate_rules(),
    }
}

fn manual_config(a: NewArgs) -> Config {
    let mut modules = a.modules;
    if !modules.iter().any(|m| m == "deps") {
        modules.insert(0, "deps".to_string());
    }
    let toolchain = a.toolchain.map(|name| {
        if !modules.iter().any(|m| m == "toolchain") {
            modules.push("toolchain".to_string());
        }
        Toolchain {
            name,
            ..Default::default()
        }
    });

    let sources = if a.sources.is_empty() {
        vec![
            match a.kind {
                TargetKind::Executable => "src/main.cpp",
                _ => "src/lib.cpp",
            }
            .to_string(),
        ]
    } else {
        a.sources
    };

    let target = Target {
        name: a.name.clone(),
        kind: a.kind,
        sources,
        headers: vec![],
        includes: a.includes,
        defines: a.defines,
        link_libs: a.link_libs,
        link_packages: a.packages.clone(),
    };

    let mut cfg = Config {
        project: Project {
            name: a.name,
            version: "0.1.0".to_string(),
            cmake_minimum_required: "3.20".to_string(),
            languages: vec!["CXX".to_string()],
            description: None,
            std: a.std,
            modules,
            packaging: a.packaging,
        },
        targets: vec![target],
        packages: {
            let rules: Vec<crate::repo::SystemRule> = repo::discover_system()
                .unwrap_or_default()
                .into_iter()
                .map(|(_, r)| r)
                .collect();
            a.packages
                .iter()
                .map(|spec| system_package_from_spec(spec, &rules))
                .collect()
        },
        tests: if a.tests {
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
    cfg
}

fn module_desc(m: &str) -> &str {
    match m {
        "warnings" => "编译器警告辅助函数 cmt_enable_warnings",
        "deps" => "集中管理 find_package 依赖",
        "utils" => "通用工具函数",
        "toolchain" => "交叉编译工具链文件",
        _ => "",
    }
}

/// 解析 `--package` 参数：`NAME[@版本][!]`（`!` 表示 optional，非 REQUIRED）。
/// 目录内的包自动带上 CONFIG/COMPONENTS/版本提示等元数据。
fn system_package_from_spec(spec: &str, rules: &[crate::repo::SystemRule]) -> Package {
    let (rest, required) = match spec.strip_suffix('!') {
        Some(r) => (r, false),
        None => (spec, true),
    };
    let (name, version) = match rest.split_once('@') {
        Some((n, v)) => (n, Some(v.to_string())),
        None => (rest, None),
    };
    let mut pkg = match rules.iter().find(|r| r.name == name) {
        Some(rule) => interactive::package_from_system_rule(rule),
        None => Package {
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
        },
    };
    pkg.required = required;
    if version.is_some() {
        pkg.version = version;
    }
    pkg
}
