# cmaketool

CMake 文件生成器：交互式或命令行创建 CMakeLists.txt、.cmake 模块和项目骨架，
管理 system / custom / vcpkg 三类依赖来源。

## 命令总览

```bash
cmaketool init [-o <dir>] [--name <name>]   # 交互式创建项目，全量生成文件
cmaketool deps [-o <dir>]                   # 交互式增量追加依赖到 cmake/deps.cmake
cmaketool new -n <name> ...                 # 手动参数直接生成
cmaketool register custom [<dir>] [--force] # 注册 custom 本地库或 FetchContent 规则
cmaketool register system [--force]         # 注册 system find_package 映射规则
cmaketool register vcpkg [--force]          # 注册 vcpkg 包规则

# 仓库与模块管理
cmaketool list-modules   # 查看可用 cmake 模块
cmaketool list-custom    # 列出中心仓库 custom 包
cmaketool validate       # 校验中心仓库规则
```

> **注意：`init` 会全量覆盖。** `cmaketool init` 在已生成过的目录上再次运行
> 时，会以本次交互的选择**重新生成** `CMakeLists.txt` 和 `cmake/*.cmake`
> 全部文件，之前的自定义修改会被覆盖。项目内已有源文件（如 `src/main.cpp`）
> 不会被覆盖或删除。如只需增量加依赖，用 `cmaketool deps`，不要重跑 `init`。

## 交互式创建（init）

```bash
cmaketool init                # 在当前目录交互提问
cmaketool init -o myproj      # 在 myproj/ 下创建
cmaketool init --name demo    # 跳过项目名提问，其余仍交互
```

提问流程：项目名、版本号、语言、C++ 标准、目标类型（executable / static /
shared）、目标名、源文件、依赖选择（见下节）、是否启用 CTest / CPack、
附加 cmake 模块。选中了依赖时，每个 target 会生成 `cmt_setup_deps(<target>)`
调用，勾选 warnings 时再生成 `cmt_enable_warnings(<target>)`。

## 增量添加依赖（deps）

`cmaketool deps` 在已有项目上**增量追加**依赖，不重写整个文件（项目需已有
`CMakeLists.txt`，否则提示先运行 `init`）：

```bash
cd myproj
cmaketool deps
```

行为要点：

- **从空选择开始**：交互列表不预选已有依赖，每次勾选的都是要新加的。
- **只增不移**：没有移除依赖的入口；需要移除时手动编辑 `cmake/deps.cmake`，
  或重跑 `init` 重新选择。
- **追加到 `cmake/deps.cmake`**：新包插入守卫内全局声明段与
  `endfunction()` 前的 target 配置段，已有内容原样保留。
- **去重**：已存在的依赖（custom 看 `third_party/<name>/`，vcpkg 看
  `vcpkg.json`，system 看 `deps.cmake` 的 system 段）会提示「已在项目中，
  跳过」。
- **fresh 场景**：项目里还没有 `cmake/deps.cmake` 时自动创建，并给
  `CMakeLists.txt` 打钩子（`include(cmake/deps.cmake)` + 每个 target 后
  `cmt_setup_deps(<name>)`）。

custom 包复制到 `third_party/`，vcpkg 包合并进 `vcpkg.json`。新增 vcpkg
依赖时会自动更新 `CMakePresets.json`：给 base 预设写入 vcpkg 工具链
（`CMAKE_TOOLCHAIN_FILE`），项目有 `cmake/toolchain.cmake` 时追加
`VCPKG_CHAINLOAD_TOOLCHAIN_FILE`，所选包声明 triplet 时写入
`VCPKG_TARGET_TRIPLET`；预设文件不存在时提示重跑 `init`。

## 依赖三来源

依赖在 init / deps 的「依赖类别」步骤选择，三类可自由组合。选择界面是树形导航：
`↑↓` 移动，`→`/`Enter` 进入下一层，`←` 返回上一层（顶层按 `←` 无动作，
选择“完成”后结束），
包列表里 `Space` 勾选、`→` 直接进入当前包的配置（system 的 REQUIRED/版本/宏、
vcpkg 的 REQUIRED/features/宏、custom 的规则摘要/宏），`Enter` 确认勾选。按 `←` 返回时，
如果选择或配置发生变化，会先询问是否保存后返回；没有变化则直接返回。
列表超过终端高度时按页显示；确认后会像其他 init 控件一样在主屏保留
`提示: 选择结果`，方便回看整个配置过程。

| 来源 | 获取方式 | 集成方式 |
| ---- | -------- | -------- |
| system | 中心仓库映射表 + find_package 查找系统已安装的库 | 规则表给出各包真实链接 target（如 OpenMP→`OpenMP::OpenMP_CXX`、Boost→`Boost::headers`），支持最低版本、CONFIG 模式与可选（非 REQUIRED）依赖 |
| custom | 中心仓库规则 + 本地源码/产物 | `add_subdirectory` / `prebuilt` / `fetchcontent` |
| vcpkg | vcpkg 包管理器（manifest 模式） | 生成 `vcpkg.json` + `CMakePresets.json` |

三类来源可以混用：system 包走 find_package，custom 包拷入 `third_party/`
后按规则集成，vcpkg 包声明在 manifest 里、经 vcpkg 工具链安装后按
`<name>::<link_name>` 链接。

### system：中心仓库映射表

system 依赖与 custom/vcpkg 一样来自中心仓库的 `<root>/system/<pkg>/`
规则文件，规则写死各家 find_package 模块真实的链接 target（不能想当然
拼 `<name>::<name>`）：

```toml
# <root>/system/OpenMP/cmaketool.toml
name = "OpenMP"                    # 包名（= find_package 名，应与目录名一致）
description = "多线程并行"          # 选择界面展示
links = ["OpenMP::OpenMP_CXX"]     # 默认（CXX 工程）链接 target
c_links = ["OpenMP::OpenMP_C"]     # C 工程的链接 target（空则回退 links）
version_hint = "4.5"               # 交互式提问最低版本时的提示
```

| 字段 | 必需 | 说明 |
| ---- | ---- | ---- |
| `name` | 是 | 包名（= find_package 名），应与目录名一致 |
| `description` | 否 | 选择界面展示 |
| `config` | 否 | `find_package(... CONFIG)`，只提供 config 包的库（fmt/spdlog/Qt6）需要 |
| `components` | 否 | 默认 `COMPONENTS` 列表（Qt6 必须显式声明） |
| `links` | 否 | 默认链接 target 列表；为空回退 `<name>::<name>`，`validate` 会告警 |
| `c_links` | 否 | C 工程的链接 target 列表（如 OpenMP 的 OpenMP_C），空则回退 links |
| `version_hint` | 否 | 交互式提问最低版本时的提示文本，None 表示不提问 |
| `[[defines]]` | 否 | 库自带宏（可多条）：`name` + `kind`（`bool`/`string`）+ `description` + bool 宏的 `default` / string 宏的 `hint` |

语言解析：CXX 工程链 `links`，C 工程链 `c_links`（空则回退 `links`），
C+CXX 混合工程两个列表取并集。

交互选择 system 包时逐个提问：是否 REQUIRED（默认是，选否则生成可选依赖，
链接用 `if(TARGET ...)` 守卫，缺库也能配置通过）、最低版本（回车跳过），
以及映射表声明的宏——bool 宏 Confirm 是否定义（默认取规则 `default`），
string 宏输入值（回车跳过）。所选宏渲染为
`target_compile_definitions(${target} PRIVATE ...)`（bool 宏为裸名、
string 宏为 `NAME=value`）。`new --package` 非交互，宏取规则默认值
（bool 宏 `default=true` 的带上，string 宏跳过）。

例（SDL2）：

```toml
name = "SDL2"
links = ["SDL2::SDL2"]
version_hint = "2.0"

[[defines]]
name = "SDL_MAIN_HANDLED"
description = "SDL 不接管 main 函数"
kind = "bool"
default = true

[[defines]]
name = "SDL_ASSERT_LEVEL"
description = "断言级别（0 禁用）"
kind = "string"
hint = "2"
```

vcpkg 规则同样使用 `[[defines]]`；custom 为了与 prebuilt 的固定
`defines = [...]` 兼容，使用 `[[define_options]]`。两者的子字段和交互方式
与 system 一致，选中结果也会生成 `target_compile_definitions`。

`new --package` 也从同一张映射表取元数据。

### 中心仓库

custom、vcpkg、system、toolchain 四类资源都放在全局中心仓库，根目录默认是
`~/.local/share/CMakeTools/repositories`（即 `dirs::data_dir()/CMakeTools/repositories`），
可用环境变量 `CMAKETOOL_REPOSITORIES` 覆盖：

```
<root>/
├── custom/<pkg>/cmaketool.toml + src/      # 手动库规则 + 源码/产物
├── vcpkg/<pkg>/cmaketool.toml              # vcpkg 包规则
├── system/<pkg>/cmaketool.toml             # system find_package 映射表
└── toolchains/<name>/cmaketool.toml        # 交叉编译工具链模板
```

### custom：规则化手动库

custom 依赖来自中心仓库的 `<root>/custom/<pkg>/`：

```
<root>/custom/<pkg>/
├── cmaketool.toml   # 规则文件（name 应与目录名一致）
└── src/             # 源码或预编译产物
```

选中 custom 包后，把 `src/` 递归复制到项目的 `third_party/<pkg>/`，并顺带
复制 `cmaketool.toml` 用于溯源。目标目录已存在时直接跳过，不覆盖（幂等）。
规则 name 与目录名不一致时只提示、不报错。

#### 注册依赖规则

`register` 按依赖来源分为 `custom`、`system`、`vcpkg` 三个子命令：

```bash
cmaketool register custom                  # 注册当前目录
cmaketool register custom ../mylib         # 注册指定目录
cmaketool register custom ../mylib --force # 覆盖同名 custom 包
cmaketool register system                  # 注册 find_package 映射规则
cmaketool register vcpkg                   # 注册 vcpkg 包规则
```

`register custom` 会交互询问库名、集成方式、描述、版本、对应集成方式的
专属字段以及 bool/string 编译宏配置。目录参数缺省为当前目录；`add_subdirectory` 和 `prebuilt` 会把源目录的内容递归复制到
`<root>/custom/<name>/src/`（自动忽略 `.git/`）；`fetchcontent` 只生成规则文件，
不复制本地目录。FetchContent 当前只接受 Git 仓库 URL。符号链接暂不支持，
遇到时注册失败并保留原仓库内容。

`register system` 会询问 find_package 名称、CONFIG 模式、COMPONENTS、C/CXX
链接 target、最低版本提示，以及 bool/string 编译宏配置，并写入
`<root>/system/<name>/cmaketool.toml`。

`register vcpkg` 会询问 port、链接 target 后缀、features、triplet、展示版本、
manifest 最低版本、builtin-baseline 和 bool/string 编译宏配置，并写入
`<root>/vcpkg/<name>/cmaketool.toml`。

三类注册都会先在中心仓库同一文件系统内创建暂存规则并复用对应的 `validate`
校验；全部成功后才安装到正式目录，不留下半成品。中心仓库已有同名规则时
默认拒绝覆盖；只有在具体子命令后显式传入 `--force` 才会备份并替换旧规则。

配套命令：

- `cmaketool register custom|system|vcpkg`：向中心仓库注册依赖规则
- `cmaketool list-custom`：列出中心仓库所有 custom 包（名称、版本、集成方式、描述）
- `cmaketool validate`：校验全部规则（custom / vcpkg / system / toolchains），
  逐包打印 `✓` / `✗`，检查解析、`src/` 存在性、prebuilt 的 include_dir/lib_dir
  路径、fetchcontent 的 url 与 sha256 格式、system 规则 links 声明；
  任一包失败则非零退出

#### 规则文件格式（cmaketool.toml）

| 字段 | 必需 | 说明 |
| ---- | ---- | ---- |
| `name` | 是 | 包名，应与目录名一致 |
| `integration` | 是 | 集成方式：`add_subdirectory` / `prebuilt` / `fetchcontent` |
| `description` | 否 | 描述，`list-custom` 和 init/deps 选择界面中展示 |
| `version` | 否 | 版本号；fetchcontent 时作为 `GIT_TAG`，未声明则用 `main` |
| `target` | 否 | 要链接的 CMake target，缺省为包名 |
| `subdir` | 否 | `add_subdirectory` 的相对路径（相对 `third_party/<pkg>/`）；fetchcontent 时作为 `SOURCE_SUBDIR`，缺省 `"."` |
| `include_dir` | 否 | prebuilt 的 include 目录（相对 `src/`），生成 `target_include_directories` |
| `lib_dir` | 否 | prebuilt 的库目录（相对 `src/`），生成 `target_link_directories`，`validate` 校验存在性 |
| `libs` | 否 | prebuilt 要链接的库名列表 |
| `defines` | 否 | prebuilt 要注入的编译宏列表 |
| `[[define_options]]` | 否 | custom 包的可交互宏配置，字段与 system 的 `[[defines]]` 一致 |
| `url` | 是（fetchcontent） | 远程 git 仓库地址 |
| `url_sha256` | 否 | 远程产物校验值，生成 `URL_HASH SHA256=...`；`validate` 要求 64 位十六进制 |
| `shallow` | 否 | fetchcontent 浅克隆（`GIT_SHALLOW TRUE`） |
| `exclude_from_all` | 否 | `add_subdirectory(... EXCLUDE_FROM_ALL)`，跳过第三方库的 install/tests 等 ALL 目标 |
| `system` | 否 | `add_subdirectory(... SYSTEM)`，第三方头文件按 SYSTEM 处理（压制警告） |
| `min_cmake` | 否 | 最低 CMake 版本要求，当前版本预留、未使用 |

`integration` 解析不区分大小写，`_` 和 `-` 也可省略，`addsubdirectory`、
`add-subdirectory` 均等价于 `add_subdirectory`。

#### add_subdirectory

源码自带 CMakeLists.txt，拷入 `third_party/<pkg>/` 后直接
`add_subdirectory` 并链接规则声明的 target：

```toml
name = "zlib"
integration = "add_subdirectory"
description = "zlib 源码（自带 CMakeLists.txt）"
target = "zlibstatic"
subdir = "."                  # 可省略，默认 "."
exclude_from_all = true       # 可选：跳过 ALL 目标
system = true                 # 可选：头文件 SYSTEM 化
```

生成的 CMake：

```cmake
add_subdirectory(third_party/zlib EXCLUDE_FROM_ALL SYSTEM)
target_link_libraries(demo PRIVATE zlibstatic)
```

#### prebuilt

`src/` 里放预编译产物（头文件、库文件），按 include/lib/define 描述集成：

```toml
name = "sdl"
integration = "prebuilt"
include_dir = "include"            # 对应 src/include
libs = ["SDL2", "SDL2main"]
defines = ["SDL_MAIN_HANDLED"]
```

生成的 CMake 挂在链接它的 target 上：

```cmake
target_include_directories(demo PRIVATE third_party/sdl/include)
target_link_libraries(demo PRIVATE SDL2 SDL2main)
target_compile_definitions(demo PRIVATE SDL_MAIN_HANDLED)
```

#### fetchcontent

远程拉取，不需要本地 `src/` 目录，`validate` 也只要求 url 非空：

```toml
name = "fmt"
integration = "fetchcontent"
url = "https://github.com/fmtlib/fmt"
version = "10.2.1"                 # 未声明时 GIT_TAG 用 "main"
url_sha256 = "..."                 # 可选：64 位十六进制，生成 URL_HASH 锁定产物
shallow = true                     # 可选：浅克隆
target = "fmt"
```

生成的 CMake：

```cmake
include(FetchContent)
FetchContent_Declare(fmt GIT_REPOSITORY https://github.com/fmtlib/fmt GIT_TAG "10.2.1" GIT_SHALLOW TRUE URL_HASH SHA256=...)
FetchContent_MakeAvailable(fmt)
target_link_libraries(demo PRIVATE fmt)
```

### vcpkg：包管理器

vcpkg 包同样来自中心仓库的 `<root>/vcpkg/<pkg>/`，每个包一个规则文件：

```toml
# <root>/vcpkg/fmt/cmaketool.toml
name = "fmt"            # 包名（应与目录名一致）
description = "C++ 格式化库"
port = "fmt"            # vcpkg 端口名，缺省用 name
link_name = "fmt"       # 链接 target 名，缺省用 name
features = ["unicode"]  # 端口 features
triplet = ""            # 交叉编译时的目标 triplet
version = "10.2.1"      # 展示用
version_min = "10.2.1"  # 可选：manifest 依赖的 "version>=" 约束
baseline = "..."        # 可选：manifest 顶层 builtin-baseline（锁定 vcpkg 仓库版本）

[[defines]]
name = "FMT_HEADER_ONLY"
kind = "bool"
default = false
```

选择 vcpkg 包后生成 `vcpkg.json`（manifest 模式，顶层 `dependencies`，
每项 `name` + 可选 `features`/`version>=`；任一包规则带 baseline 时写入
顶层 `builtin-baseline`）：

```json
{
  "builtin-baseline": "f7423ee180c4b7f40d43402c2feb3859161ef625",
  "dependencies": [
    { "name": "fmt", "features": ["unicode"], "version>=": "10.2.1" },
    { "name": "sdl2" }
  ]
}
```

`deps.cmake` 里为每个 vcpkg 包生成 `find_package(<port> CONFIG REQUIRED)`，
`target_link_libraries` 链接 `<name>::<link_name>`（link_name 缺省用 name）。
manifest 只负责声明与安装，vcpkg 工具链由 `CMakePresets.json` 启用。

`CMakePresets.json` 有 vcpkg 包时，base 预设的 `cacheVariables` 写入 vcpkg
工具链；若同时配了交叉编译工具链，会追加 `VCPKG_CHAINLOAD_TOOLCHAIN_FILE`
指向 `cmake/toolchain.cmake`，让 vcpkg 工具链加载自定义工具链；vcpkg 包
声明了 `triplet` 时还会写入 `VCPKG_TARGET_TRIPLET`：

```json
"cacheVariables": {
  "CMAKE_TOOLCHAIN_FILE": "$env{VCPKG_ROOT}/scripts/buildsystems/vcpkg.cmake",
  "VCPKG_CHAINLOAD_TOOLCHAIN_FILE": "${sourceDir}/cmake/toolchain.cmake",
  "VCPKG_TARGET_TRIPLET": "arm64-linux"
}
```

### toolchain：中心仓库模板

工具链不再逐项填写，而是从中心仓库的 `<root>/toolchains/<name>/cmaketool.toml`
选择模板。模板字段：

```toml
# <root>/toolchains/arm-none-eabi/cmaketool.toml
name = "arm-none-eabi"
description = "ARM Cortex-M 交叉编译工具链"
system_name = "Generic"
system_processor = "arm"
# c_compiler = ""      # 缺省推导 <name>-gcc
# cxx_compiler = ""    # 缺省推导 <name>-g++
# sysroot = ""
c_flags = ["-mcpu=cortex-m4", "-mthumb"]
cxx_flags = []
linker_flags = ["-specs=nosys.specs"]
```

init 勾选 toolchain 模块后从模板列表选择（选项末尾可「跳过，不配置工具链」）；
中心仓库没有模板时提示后跳过，不阻塞流程。`cmaketool validate` 会一并校验
toolchains 模板。

## 生成文件结构

以 `cmaketool init`（选中 OpenMP + zlib + warnings）为例：

```
myproj/
├── CMakeLists.txt
├── CMakePresets.json            # 总是生成
├── vcpkg.json                   # 有 vcpkg 包时
├── cmake/
│   ├── deps.cmake               # deps 模块（有依赖时）
│   ├── compiler_flags.cmake     # warnings 模块
│   └── utils.cmake              # utils 模块（如勾选）
├── third_party/
│   └── zlib/                    # custom 包（复制自中心仓库）
└── src/
    └── main.cpp                 # 占位源文件（已存在则保留）
```

`CMakeLists.txt` 依赖区：

```cmake
# ---------- 依赖 ----------
# 每个 target 调用 cmt_setup_deps(<target>) 完成依赖配置
include(cmake/deps.cmake)
```

每个 target 后：

```cmake
# target: demo
add_executable(demo src/main.cpp)
cmt_setup_deps(demo)
cmt_enable_warnings(demo)   # 勾选 warnings 模块时
```

`cmake/deps.cmake` 结构：`function(cmt_setup_deps target)` 守卫内全局声明
（system find_package / custom add_subdirectory+FetchContent / vcpkg
find_package CONFIG），target 段 prebuilt include/lib/define +
`target_link_libraries(${target} PRIVATE ...)`：

```cmake
# Generated by cmaketool — 集中管理三方依赖
# 用法: 在 CMakeLists.txt 中为每个 target 调用 cmt_setup_deps(<target>)

function(cmt_setup_deps target)
    # 全局依赖声明（首次调用时执行，避免重复 add_subdirectory/find_package）
    if(NOT CMT_DEPS_GLOBALS_DONE)
        set(CMT_DEPS_GLOBALS_DONE TRUE CACHE INTERNAL "cmaketool deps globals initialized")
        # ---------- system ----------
        find_package(OpenMP REQUIRED)

        # ---------- custom ----------
        add_subdirectory(third_party/zlib/.)

    endif()

    # ---------- target 依赖配置 ----------
    target_link_libraries(${target} PRIVATE OpenMP::OpenMP_CXX zlibstatic)
endfunction()
```

`CMakePresets.json` 总是生成，base（hidden）承载公共 cacheVariables/binaryDir，
debug/release 通过 `inherits` 继承，仅各自声明 `CMAKE_BUILD_TYPE`：

```json
"configurePresets": [
  { "name": "base", "hidden": true, "displayName": "基础配置", "binaryDir": "${sourceDir}/build", "cacheVariables": { } },
  { "name": "debug", "inherits": "base", "displayName": "Debug", "binaryDir": "${sourceDir}/build/debug", "cacheVariables": { "CMAKE_BUILD_TYPE": "Debug" } },
  { "name": "release", "inherits": "base", "displayName": "Release", "binaryDir": "${sourceDir}/build/release", "cacheVariables": { "CMAKE_BUILD_TYPE": "Release" } }
],
"buildPresets": [
  { "name": "debug", "configurePreset": "debug" },
  { "name": "release", "configurePreset": "release" }
]
```

配置命令：

```bash
cmake --preset debug
cmake --build build/debug --preset debug
```

有 vcpkg 包时 base 预设 `cacheVariables` 写入
`"CMAKE_TOOLCHAIN_FILE": "$env{VCPKG_ROOT}/scripts/buildsystems/vcpkg.cmake"`；
有 toolchain 时写入 `"CMAKE_TOOLCHAIN_FILE": "${sourceDir}/cmake/toolchain.cmake"`。

## 可用模块

| 模块名 | 生成文件 | 说明 |
| ------ | -------- | ---- |
| `warnings` | `cmake/compiler_flags.cmake` | `cmt_enable_warnings(target)` 编译器警告开关 |
| `deps` | `cmake/deps.cmake` | `cmt_setup_deps(target)` 集中管理 find_package/三方依赖 |
| `utils` | `cmake/utils.cmake` | `cmt_message(msg)` 等工具函数 |
| `toolchain` | `cmake/toolchain.cmake` | 交叉编译工具链（从中心仓库模板选择，可跳过；或用 `new --toolchain <前缀>`） |

`new` 中传 `--toolchain` 自动附加 toolchain 模块并生成工具链文件，配置时用
`-DCMAKE_TOOLCHAIN_FILE=cmake/toolchain.cmake` 启用；编译器默认推导为
`<name>-gcc` / `<name>-g++`，处理器架构默认取名称第一段（如 arm-none-eabi → arm）。

## 手动参数生成（new）

```bash
cmaketool new -n demo --std c++17 -t executable \
  --sources src/main.cpp --include include \
  --package OpenMP@4.5 --package "fmt@9" --package "CURL!" --tests --packaging \
  --module warnings --module utils \
  --toolchain arm-none-eabi
```

`--package` 语法 `NAME[@版本][!]`：`@` 后为最低版本（生成
`find_package(NAME 版本 REQUIRED)`），`!` 表示非必需（不带 REQUIRED，
链接用 `if(TARGET ...)` 守卫）。中心仓库 `system/` 规则表内的包自动带上
CONFIG/COMPONENTS/链接 target 等元数据（如 `fmt@9` → `find_package(fmt 9
CONFIG REQUIRED)` 链 `fmt::fmt`）；规则表外的包回退 `<name>::<name>`。

`--module deps` 会自动加入（不必显式传）。其他选项：`--define <FOO=1>`、
`--link-lib <m>`（可重复）、`--output <dir>`。源文件未指定时默认
`src/main.cpp`（可执行）或 `src/lib.cpp`（库）。

## 生成能力

- 项目骨架（可执行 / 静态库 / 动态库 target）
- find_package 依赖（中心仓库 system/ 映射表：真实链接 target、CONFIG 模式、COMPONENTS、最低版本、可选依赖 if(TARGET) 守卫）
- custom 手动库（add_subdirectory / prebuilt / fetchcontent 三种集成，自动复制到 third_party/）
- vcpkg 包管理（中心仓库 vcpkg/ 规则目录 → vcpkg.json manifest + CMakePresets.json，交叉编译时自动追加 chainload 与 triplet）
- 自定义 .cmake 模块（含交叉编译工具链，工具链从中心仓库模板选择）
- CTest 测试注册（enable_testing / add_test）
- CPack 打包配置（install 规则 + CPACK 变量）
