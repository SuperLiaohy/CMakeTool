# AGENTS.md

Rust CLI (edition 2024, requires Rust >= 1.85) that generates CMake project files.
All user-facing text (CLI help, prompts, README, code comments) is Chinese — keep it that way.

## Commands

- `cargo test` — 39 unit tests, all in `mod tests` blocks inside `src/*.rs`; no integration tests, no CI
- `cargo build --release`, then run via `./cmaketool` (gitignored symlink to `target/release/cmaketool`)
- No clippy/rustfmt config or CI; run `cargo clippy` / `cargo fmt` manually

## Architecture

- `src/main.rs` — clap subcommands: `init`, `deps`, `register`, `new`, `list-modules`, `list-custom`, `validate`; `--package` 参数语法 `NAME[@版本][!]` 在 `system_package_from_spec` 解析
- `src/config.rs` — serde models (Config/Project/Target/Package/TestSpec/Toolchain); `Config::normalize()` fills default source paths
- `src/generate.rs` — pure renderers returning in-memory `Vec<(PathBuf, String)>`; no disk I/O, no central-repo access. Tests depend on this purity. system 包链接 target 已由 `Package.links/c_links` 携带，生成侧只做语言解析（`system_link_targets`）
- `src/interactive.rs` — dialoguer prompts plus the `deps` append/merge/copy logic (not just UI); `ensure_vcpkg_preset` 增量更新 CMakePresets.json
- `src/register.rs` — `register custom|system|vcpkg` 的交互注册流程
- `src/repo.rs` — central catalog at `$CMAKETOOL_REPOSITORIES` or `~/.local/share/CMakeTools/repositories`, with `custom/`, `vcpkg/`, `system/`, `toolchains/<name>/cmaketool.toml` rule files
- `src/modules.rs` — module name → file name/content (warnings/deps/utils/toolchain)
- `src/ui.rs` — crossterm 列表控件（`select_one`/`multi_select`/`info_screen`）：树形导航 ← 返回 / → 进入配置，dialoguer 不支持自定义左右键所以自建。与 dialoguer 一样在主屏当前位置原位整帧重绘，退出时清除临时列表并保留“提示: 结果”；行按终端宽度截断（中文 2 列，`unicode-width`）、按终端高度分页，防止折行/滚屏错位与残留；**raw 模式下终端不做 NL→CRNL 转换，帧内换行必须写 `\r\n`**（只写 `\n` 会逐行累积缩进）；终端尺寸为 0 时回退 80×24

## Behavior contracts (README and tests depend on these)

- `init` fully regenerates and overwrites `CMakeLists.txt` + `cmake/*.cmake`; `deps` only appends. Do not swap these semantics
- `deps` appends into `cmake/deps.cmake` at two anchors: after the `endif()` of `if(NOT CMT_DEPS_GLOBALS_DONE)` (globals) and before `endfunction()` (target block). Missing anchors → bail. A manually restructured deps.cmake breaks `deps`
- Fresh `deps` (no deps.cmake yet): creates the file and hooks `CMakeLists.txt` — `include(cmake/deps.cmake)` after the `project(...)` line, `cmt_setup_deps(<name>)` after each `add_executable`/`add_library` line, skipping names starting with `test_`
- `new` auto-adds the `deps` module (`manual_config` in main.rs) — don't add it twice
- `deps` has no dependency-removal path; README documents manual edit or re-running `init`
- `run_deps` must detect existing deps BEFORE prompting, because `select_packages` copies custom packages into `third_party/` (comment at interactive.rs:366)
- `register` 有 custom/system/vcpkg 三个子命令：custom 本地型复制 SOURCE 内容到 `custom/<name>/src/`，fetchcontent 只写规则；三类都先暂存并复用对应校验再安装，同名默认拒绝，只有子命令的 `--force` 可替换
- 依赖选择是树形导航（`ui.rs`）：类别层 ← 无动作，选择“完成”后结束；包列表 Space 勾选、→ 进配置（system: REQUIRED/版本/宏；vcpkg: REQUIRED/features；custom: 规则摘要）、← 返回（有变化时询问是否保存）、Enter 确认添加；配置后光标保持原位（`multi_select` 的 `cur` 参数在调用方持有）
- Optional (`required=false`) system/vcpkg packages: `find_package` without REQUIRED; links go through `if(TARGET ...)` guards (`dep_links` in generate.rs splits required/optional)
- system 包元数据（links/c_links/config/components/version_hint/defines）全部来自中心仓库 `system/<pkg>/cmaketool.toml`，代码里不硬编码包名；`new`/`deps` 都查 `repo::discover_system()`。OpenMP 语言感知由 generate 侧按 `Package.links/c_links` + 工程语言解析；`deps` 从已有 CMakeLists.txt 的 `project(...)` 行解析语言（fallback CXX）
- system 映射表 `[[defines]]` 宏：交互选择时 bool 宏 Confirm（默认取规则 `default`）、string 宏输入值；渲染为 deps.cmake 里的 `target_compile_definitions`（`Package.defines`，bool 为裸名、string 为 `NAME=value`）；`new` 非交互只取 bool 默认值
- 新增 vcpkg 依赖时 `deps` 自动更新 CMakePresets.json base 预设（vcpkg 工具链 / chainload / triplet，缺预设则提示重跑 init）——不再只是打印提示

## Test quirks

- `repo.rs` tests set `CMAKETOOL_REPOSITORIES` via unsafe `std::env::set_var` (unsafe in edition 2024), serialized by a static `ENV_LOCK` mutex — keep that pattern for env-dependent tests
- Other tests use temp dirs under `std::env::temp_dir()`
- `test_ws/` and `.cache/` are gitignored local playground/cache, not part of the codebase
