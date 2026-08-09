# cmaketool

CMake 文件生成器：根据声明式配置生成 CMakeLists.txt、.cmake 模块和项目骨架。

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
```

## .cmaketool 持久化

`cmaketool init` 会把你的选项保存到 `.cmaketool/project.toml`。再次运行
`cmaketool init` 时自动读取该文件作为提示的初始值，实现迭代修改；加
`--reset` 可忽略已保存配置重新开始。

```bash
cmaketool init -o myproj        # 首次，交互提问
cd myproj && cmaketool init     # 再次运行：默认值来自 .cmaketool/project.toml
```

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

## 可用模块

| 模块名 | 生成文件 | 说明 |
| ------ | -------- | ---- |
| `warnings` | `cmake/compiler_flags.cmake` | `cmt_enable_warnings(target)` 编译器警告开关 |
| `deps` | `cmake/deps.cmake` | 集中管理 find_package 调用 |
| `utils` | `cmake/utils.cmake` | `cmt_message(msg)` 等工具函数 |
| `toolchain` | `cmake/toolchain.cmake` | 交叉编译工具链（配置 `[toolchain]` 节，或用 `new --toolchain <前缀>`） |

`[toolchain]` 节存在（或在 `new` 中传 `--toolchain`）即自动生成工具链文件，
配置时用 `-DCMAKE_TOOLCHAIN_FILE=cmake/toolchain.cmake` 启用，编译器默认推导为
`<name>-gcc` / `<name>-g++`，处理器架构默认取名称第一段（如 arm-none-eabi → arm）。

## 生成能力

- 项目骨架（可执行 / 静态库 / 动态库 target）
- find_package 依赖（支持 COMPONENTS、REQUIRED、自定义链接名）
- 自定义 .cmake 模块（含交叉编译工具链）
- CTest 测试注册（enable_testing / add_test）
- CPack 打包配置（install 规则 + CPACK 变量）
