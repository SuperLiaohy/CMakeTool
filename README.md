# cmaketool

CMake 文件生成器：根据声明式配置生成 CMakeLists.txt、.cmake 模块和项目骨架，
支持 system / custom / vcpkg 三类依赖来源。

## 三种模式

```bash
# 1. 交互式引导
cmaketool init

# 2. 配置文件生成
cmaketool generate demo.toml

# 3. 手动参数生成
cmaketool new -n demo --std c++17 -t executable \
  --sources src/main.cpp --include include \
  --package OpenMP --tests --packaging \
  --module warnings --module deps --module utils \
  --toolchain arm-none-eabi
```

其他命令：

```bash
cmaketool list-modules   # 查看可用 cmake 模块
cmaketool list-custom    # 列出中心仓库 custom 包
cmaketool validate       # 校验中心仓库 custom 规则
```

## project.toml 持久化

`cmaketool init` 会把你的选项保存到项目根目录的 `project.toml`。再次运行
`cmaketool init` 时自动读取该文件作为提示的初始值，实现迭代修改；加
`--reset` 可忽略已保存配置重新开始。

```bash
cmaketool init -o myproj        # 首次，交互提问
cd myproj && cmaketool init     # 再次运行：默认值来自 project.toml
```

该文件同时也是 `cmaketool generate` 的合法配置，可直接复用：
`cmaketool generate myproj/project.toml`。

## 配置文件示例

```toml
[project]
name = "demo"
version = "1.2.0"
description = "Demo project"
cmake_minimum_required = "3.21"
languages = ["C", "CXX"]
std = "c++17"

packaging = true
modules = ["warnings", "deps", "utils"]

[[packages]]
name = "OpenMP"
components = ["omp"]
required = true

[[packages]]
name = "Boost"
link_name = "boost"

[toolchain]
name = "arm-none-eabi"
system_name = "Generic"
system_processor = "arm"
sysroot = "/opt/arm-none-eabi"
c_flags = ["-mcpu=cortex-m4", "-mthumb"]
cxx_flags = ["-mcpu=cortex-m4", "-mthumb"]
linker_flags = ["-specs=nosys.specs"]

[[targets]]
name = "demo"
type = "executable"          # executable | static | shared
sources = ["src/main.cpp"]
includes = ["include"]
defines = ["DEMO_VERSION=\"1.2\""]
link_packages = ["OpenMP"]

[[targets]]
name = "demo_core"
type = "static"
sources = ["src/lib.cpp"]
headers = ["include/demo.hpp"]
link_libs = ["m"]

[[tests]]
name = "core_test"
sources = ["tests/test.cpp"]
link_targets = ["demo_core"]
```

配置里列出的源文件如果不存在，会自动生成占位文件（可执行 main / 库函数 / 测试骨架）。

`[[packages]]` 默认是 system 来源（find_package），也可声明为 custom 或
vcpkg，写法见下节「依赖管理」。

## 依赖管理

项目依赖支持三种来源。`cmaketool init` 的「依赖类别」步骤可以反复进入、
自由组合；`project.toml` 中每个包用 `source` 字段区分来源。

| 来源 | `source` | 获取方式 | 集成方式 |
| ---- | -------- | -------- | -------- |
| system | `system` | find_package 查找系统已安装的库 | `find_package(...)`，target 链接 `<name>::<name>` |
| custom | `custom` | 中心仓库规则 + 本地源码/产物 | `add_subdirectory` / `prebuilt` / `fetchcontent` |
| vcpkg | `vcpkg` | vcpkg 包管理器（manifest 模式） | 生成 `vcpkg.json` + `CMakePresets.json` |

三类来源可以混用：system 包走 find_package，custom 包拷入 `third_party/`
后按规则集成，vcpkg 包声明在 manifest 里、经 vcpkg 工具链安装后按
`<port>::<port>` 链接。

### 中心仓库

custom、vcpkg、toolchain 三类资源都放在全局中心仓库，根目录默认是
`~/.local/share/CMakeTools/repositories`（即 `dirs::data_dir()/CMakeTools/repositories`），
可用环境变量 `CMAKETOOL_REPOSITORIES` 覆盖：

```
<root>/
├── custom/<pkg>/cmaketool.toml + src/      # 手动库规则 + 源码/产物
├── vcpkg/<pkg>/cmaketool.toml              # vcpkg 包规则
└── toolchains/<name>/cmaketool.toml        # 交叉编译工具链模板
```

### custom：规则化手动库

custom 依赖来自中心仓库的 `<root>/custom/<pkg>/`：

```
<root>/custom/<pkg>/
├── cmaketool.toml   # 规则文件（name 应与目录名一致）
└── src/             # 源码或预编译产物
```

`cmaketool init` 选中 custom 包后，把 `src/` 递归复制到项目的
`third_party/<pkg>/`，并顺带复制 `cmaketool.toml` 用于溯源。目标目录已存在
时直接跳过，不覆盖（幂等）。规则 name 与目录名不一致时只提示、不报错。

配套命令：

- `cmaketool list-custom`：列出中心仓库所有 custom 包（名称、版本、集成方式、描述）
- `cmaketool validate`：校验全部规则，逐包打印 `✓` / `✗`，检查解析、`src/`
  存在性、prebuilt 的 include_dir/lib_dir 路径、fetchcontent 的 url 是否非空；
  任一包失败则非零退出

#### 规则文件格式（cmaketool.toml）

| 字段 | 必需 | 说明 |
| ---- | ---- | ---- |
| `name` | 是 | 包名，应与目录名一致 |
| `integration` | 是 | 集成方式：`add_subdirectory` / `prebuilt` / `fetchcontent` |
| `description` | 否 | 描述，`list-custom` 和 init 选择界面中展示 |
| `version` | 否 | 版本号；fetchcontent 时作为 `GIT_TAG`，未声明则用 `main` |
| `target` | 否 | 要链接的 CMake target，缺省为包名 |
| `subdir` | 否 | `add_subdirectory` 的相对路径（相对 `third_party/<pkg>/`），缺省 `"."` |
| `include_dir` | 否 | prebuilt 的 include 目录（相对 `src/`），生成 `target_include_directories` |
| `lib_dir` | 否 | prebuilt 的库目录（相对 `src/`），`validate` 校验存在性；当前版本未在生成的 CMake 中使用 |
| `libs` | 否 | prebuilt 要链接的库名列表 |
| `defines` | 否 | prebuilt 要注入的编译宏列表 |
| `url` | 是（fetchcontent） | 远程 git 仓库地址 |
| `url_sha256` | 否 | 远程产物校验值，当前版本仅记录、未校验 |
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
subdir = "."          # 可省略，默认 "."
```

生成的 CMake：

```cmake
add_subdirectory(third_party/zlib/.)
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
target = "fmt"
```

生成的 CMake：

```cmake
include(FetchContent)
FetchContent_Declare(fmt GIT_REPOSITORY https://github.com/fmtlib/fmt GIT_TAG "10.2.1")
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
```

`cmaketool init` 选择「vcpkg 包管理器」类别后列出中心仓库中的 vcpkg 包，
选中后生成 `vcpkg.json`（manifest 模式）和 `CMakePresets.json`，`init` 与
`generate` 都会输出这两个文件；CMakeLists.txt 里只留 vcpkg 依赖的说明注释。

生成的 `vcpkg.json`：

```json
{
  "name": "demo",
  "version": "0.1.0",
  "dependencies": [
    { "name": "fmt", "features": ["unicode"] },
    { "name": "sdl2" }
  ]
}
```

`CMakePresets.json` 的 default preset 直接启用 vcpkg 工具链
（`${env.VCPKG_ROOT}/scripts/buildsystems/vcpkg.cmake`），配置命令简化为：

```bash
cmake --preset default
cmake --build build
```

manifest 只负责声明与安装，`fmt::fmt` 这类目标还需要在 CMakeLists.txt 里自行
调用对应的 `find_package(fmt CONFIG REQUIRED)` 才可用。

若项目同时配了交叉编译工具链，预设会追加 `VCPKG_CHAINLOAD_TOOLCHAIN_FILE`
指向 `cmake/toolchain.cmake`，让 vcpkg 工具链加载自定义工具链；vcpkg 包声明了
`triplet` 时还会写入 `VCPKG_TARGET_TRIPLET`：

```json
"cacheVariables": {
  "CMAKE_TOOLCHAIN_FILE": "${env.VCPKG_ROOT}/scripts/buildsystems/vcpkg.cmake",
  "VCPKG_CHAINLOAD_TOOLCHAIN_FILE": "${sourceDir}/cmake/toolchain.cmake",
  "VCPKG_TARGET_TRIPLET": "arm64-linux"
}
```

配置文件中 vcpkg 包的写法：

```toml
[[packages]]
name = "fmt"            # 链接名，生成 fmt::fmt
source = "vcpkg"
port = "fmt"            # vcpkg 端口名，缺省用 name
features = ["unicode"]  # 端口 features
triplet = "arm64-linux" # 交叉编译时的目标 triplet
```

### toolchain：中心仓库模板

工具链不再逐项填写，而是从中心仓库的 `<root>/toolchains/<name>/cmaketool.toml`
选择模板。模板字段与 `[toolchain]` 配置节一致：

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

`cmaketool init` 勾选 toolchain 模块后从模板列表选择（选项末尾可
「跳过，不配置工具链」）；中心仓库没有模板时提示后跳过，不阻塞流程。
`cmaketool validate` 会一并校验 toolchains 模板。

## 可用模块

| 模块名 | 生成文件 | 说明 |
| ------ | -------- | ---- |
| `warnings` | `cmake/compiler_flags.cmake` | `cmt_enable_warnings(target)` 编译器警告开关 |
| `deps` | `cmake/deps.cmake` | 集中管理 find_package 调用 |
| `utils` | `cmake/utils.cmake` | `cmt_message(msg)` 等工具函数 |
| `toolchain` | `cmake/toolchain.cmake` | 交叉编译工具链（从中心仓库模板选择，可跳过；或用 `new --toolchain <前缀>`） |

`[toolchain]` 节存在（或在 `new` 中传 `--toolchain`）即自动生成工具链文件，
配置时用 `-DCMAKE_TOOLCHAIN_FILE=cmake/toolchain.cmake` 启用，编译器默认推导为
`<name>-gcc` / `<name>-g++`，处理器架构默认取名称第一段（如 arm-none-eabi → arm）。
`cmaketool init` 中从中心仓库 `toolchains/` 模板选择。

## 生成能力

- 项目骨架（可执行 / 静态库 / 动态库 target）
- find_package 依赖（支持 COMPONENTS、REQUIRED、自定义链接名）
- custom 手动库（add_subdirectory / prebuilt / fetchcontent 三种集成，自动复制到 third_party/）
- vcpkg 包管理（中心仓库 vcpkg/ 规则目录 → vcpkg.json manifest + CMakePresets.json，交叉编译时自动追加 chainload 与 triplet）
- 自定义 .cmake 模块（含交叉编译工具链，工具链从中心仓库模板选择）
- CTest 测试注册（enable_testing / add_test）
- CPack 打包配置（install 规则 + CPACK 变量）
