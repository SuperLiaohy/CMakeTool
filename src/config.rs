use anyhow::Result;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Config {
    pub project: Project,
    #[serde(default)]
    pub targets: Vec<Target>,
    #[serde(default)]
    pub packages: Vec<Package>,
    #[serde(default)]
    pub tests: Vec<TestSpec>,
    #[serde(default)]
    pub toolchain: Option<Toolchain>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Project {
    pub name: String,
    #[serde(default = "d_version")]
    pub version: String,
    #[serde(default = "d_minimum")]
    pub cmake_minimum_required: String,
    #[serde(default = "d_langs")]
    pub languages: Vec<String>,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub std: Option<String>,
    #[serde(default)]
    pub modules: Vec<String>,
    #[serde(default)]
    pub packaging: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize, Serialize, clap::ValueEnum)]
#[serde(rename_all = "lowercase")]
#[clap(rename_all = "lowercase")]
pub enum TargetKind {
    #[default]
    Executable,
    Static,
    Shared,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Target {
    pub name: String,
    #[serde(rename = "type", default)]
    pub kind: TargetKind,
    #[serde(default)]
    pub sources: Vec<String>,
    #[serde(default)]
    pub headers: Vec<String>,
    #[serde(default)]
    pub includes: Vec<String>,
    #[serde(default)]
    pub defines: Vec<String>,
    #[serde(default)]
    pub link_libs: Vec<String>,
    #[serde(default)]
    pub link_packages: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum PkgSource {
    #[default]
    System,
    Custom,
    Vcpkg,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CustomIntegration {
    #[default]
    AddSubdirectory,
    Prebuilt,
    FetchContent,
}

/// 兼容 `add_subdirectory` / `addsubdirectory` / `add-subdirectory` /
/// `fetchcontent` / `fetch_content` / `fetch-content` 等写法，统一输出
/// `add_subdirectory` / `prebuilt` / `fetchcontent`。
mod integration_serde {
    use serde::{Deserialize, Deserializer, Serializer, de::Error};

    use super::CustomIntegration;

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

impl<'de> serde::Deserialize<'de> for CustomIntegration {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        integration_serde::deserialize(deserializer)
    }
}

impl serde::Serialize for CustomIntegration {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        integration_serde::serialize(self, serializer)
    }
}

#[derive(Debug, Clone, Deserialize, Serialize, Default)]
pub struct CustomDep {
    #[serde(default)]
    pub integration: CustomIntegration,
    /// 要链接的 CMake target
    #[serde(default)]
    pub target: Option<String>,
    /// add_subdirectory 相对路径（默认 "."）；fetchcontent 时作为 SOURCE_SUBDIR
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
    /// 溯源用；fetchcontent 时作为 GIT_TAG
    #[serde(default)]
    pub version: Option<String>,
    /// add_subdirectory 时跳过第三方库的 install/tests 等 ALL 目标
    #[serde(default)]
    pub exclude_from_all: bool,
    /// add_subdirectory 时把第三方头文件标记为 SYSTEM（压制其警告）
    #[serde(default)]
    pub system: bool,
    /// fetchcontent 浅克隆（GIT_SHALLOW）
    #[serde(default)]
    pub shallow: bool,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Package {
    pub name: String,
    #[serde(default)]
    pub components: Vec<String>,
    #[serde(default)]
    pub link_name: Option<String>,
    #[serde(default = "d_true")]
    pub required: bool,
    #[serde(default)]
    pub source: PkgSource,
    #[serde(default)]
    pub custom: Option<CustomDep>,
    /// vcpkg 端口名
    #[serde(default)]
    pub port: Option<String>,
    /// vcpkg features
    #[serde(default)]
    pub features: Vec<String>,
    #[serde(default)]
    pub triplet: Option<String>,
    /// system：find_package 最低版本（如 "4.5"）；vcpkg：find_package 版本约束
    #[serde(default)]
    pub version: Option<String>,
    /// system：CONFIG 模式 find_package（对只提供 config 包的库如 fmt/Qt6 必须）
    #[serde(default)]
    pub config: bool,
    /// system：默认（CXX 工程）链接 target 列表，取自中心仓库规则
    #[serde(default)]
    pub links: Vec<String>,
    /// system：C 工程的链接 target 列表（如 OpenMP 的 OpenMP_C）；空则回退 links
    #[serde(default)]
    pub c_links: Vec<String>,
    /// system：所选宏（映射表 defines 交互结果），bool 宏为裸名、string 宏为 NAME=value，
    /// 渲染为 target_compile_definitions
    #[serde(default)]
    pub defines: Vec<String>,
    /// vcpkg：manifest 依赖的 "version>=" 约束
    #[serde(default)]
    pub version_min: Option<String>,
    /// vcpkg：manifest 顶层 builtin-baseline（取自所选 vcpkg 包规则）
    #[serde(default)]
    pub baseline: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct TestSpec {
    pub name: String,
    #[serde(default)]
    pub sources: Vec<String>,
    #[serde(default)]
    pub link_targets: Vec<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Toolchain {
    #[serde(default = "d_tc_name")]
    pub name: String,
    #[serde(default = "d_tc_system")]
    pub system_name: String,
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

fn d_version() -> String {
    "0.1.0".to_string()
}

fn d_minimum() -> String {
    "3.20".to_string()
}

fn d_langs() -> Vec<String> {
    vec!["CXX".to_string()]
}

fn d_true() -> bool {
    true
}

impl Default for Toolchain {
    fn default() -> Self {
        Self {
            name: d_tc_name(),
            system_name: d_tc_system(),
            system_processor: None,
            c_compiler: None,
            cxx_compiler: None,
            sysroot: None,
            c_flags: vec![],
            cxx_flags: vec![],
            linker_flags: vec![],
        }
    }
}

fn d_tc_name() -> String {
    "arm-none-eabi".to_string()
}

fn d_tc_system() -> String {
    "Generic".to_string()
}

impl Config {
    pub fn normalize(&mut self) {
        for t in &mut self.targets {
            if t.sources.is_empty() {
                t.sources = vec![
                    match t.kind {
                        TargetKind::Executable => "src/main.cpp",
                        _ => "src/lib.cpp",
                    }
                    .to_string(),
                ];
            }
        }
        for t in &mut self.tests {
            if t.sources.is_empty() {
                t.sources = vec![format!("tests/{}.cpp", t.name)];
            }
        }
    }
}
