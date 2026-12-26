# 仓库协作规则

以下规则适用于整个仓库。

- 未经用户明确允许，禁止新增或修改任何测试，包括测试文件和源代码中的测试用例。
- 未经用户明确允许，禁止新增或修改根目录 `docs/` 及其所有子目录下的任何内容。

## 目录设计

以下路径均相对于仓库根目录。新增文件时先按职责选择已有目录，避免为同一用途建立多个入口。

| 路径 | 用途与边界 |
| --- | --- |
| `.github/` | GitHub 仓库配置。 |
| `.github/workflows/` | 持续集成流程。通过根目录的 `just ci` 运行检查和打包，保持本地与 CI 使用同一套命令。 |
| `docs/` | 架构设计、开发约定和实机验收清单。新增或修改内容须遵守上方授权规则。 |
| `firmware/` | Rust 工作区和主应用包。这里管理 Cargo 清单、依赖锁文件、构建配置和 Flash 分区表。 |
| `firmware/.cargo/` | 本工程专用的 Cargo 目标和链接参数。不要写入本机绝对路径或个人配置。 |
| `firmware/src/` | 应用层。`main.rs` 负责设备启动和选择应用，`lib.rs` 组织业务状态与事件处理，`view.rs` 负责界面绘制。 |
| `firmware/crates/` | 工作区内部可复用的 Rust 包。单个应用专用的逻辑留在应用层。 |
| `firmware/crates/passport-core/` | 跨平台应用接口和通用逻辑。包根目录管理依赖，源码放在 `src/`。 |
| `firmware/crates/passport-core/src/` | 定义应用接口、事件和 PCM 数据类型，处理按键状态、传感器有效性、重试策略和分块绘图。保持可在电脑上运行，不引入 ESP32 外设类型。 |
| `firmware/crates/passport-bsp/` | AI Passport 板级支持包。包根目录管理硬件依赖，源码放在 `src/`。 |
| `firmware/crates/passport-bsp/src/` | `board.rs` 统一分配引脚、总线和 DMA 并调度外设。音频、按键采样、屏幕和六轴驱动分别放在对应模块。 |
| `firmware/examples/` | 可独立运行的 Rust 示例和电脑端模拟器。复用应用代码，避免另写一套业务逻辑。 |
| `firmware/target/` | 自动生成的编译缓存、ELF、固件镜像、校验报告和模拟画面。不放源码，不纳入 Git。 |
| `licenses/` | 第三方许可原文及归属声明。 |
| `scripts/` | 电脑端脚本的统一入口。按用途组织子目录，避免在根目录重新建立 `tools/`。 |
| `scripts/tools/` | NFC 数据生成、固件镜像校验等工具及其现有测试。测试同样受上方授权规则约束。 |

## 文件放置与依赖方向

- 根目录的 `README.md` 是开发入口，`HARDWARE.md` 记录硬件规格和引脚依据，`Justfile` 统一提供构建、检查和打包命令，`.gitignore` 管理本地文件和生成物，`AGENTS.md` 维护协作规则。
- 业务逻辑和板级驱动都依赖 `passport-core`。由 `main.rs` 将应用交给 `passport-bsp` 运行。业务代码通过事件和回调使用硬件，避免直接访问寄存器或重复初始化外设。
- 例如，修改按下 OK 后执行的动作放在应用层，修改长按判定放在 `passport-core/src/input.rs`，修改 ADC 采样放在 `passport-bsp/src/buttons.rs`。后两个路径均位于 `firmware/crates/` 下。
- 本机私有配置放在已忽略的 `.local/`。不要暂存密钥、设备备份、编译产物或 Python 缓存。
- 如需新增或调整目录，先核对现有职责，随改动更新本文件中的路径说明及相关构建引用。涉及测试或 `docs/` 时仍须先获得用户明确允许。
