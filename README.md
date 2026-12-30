# AI Passport Motion · ESP32-C3

Rust 2024 / no_std / 8 MiB Flash / 无 PSRAM。默认固件是 BLE 麦克风产品（见下节），同时保留硬件自检应用。当前通过主机模拟和交叉编译，实机状态见 [验收清单](docs/acceptance.md)。

## 快速开始

本机验证使用 Rust 1.94.0、just 1.60.0、espflash 4.3.0 和 Python 3。新环境执行以下命令。Linux 构建 espflash 可能还需安装 libudev-dev 和 pkg-config。

```sh
rustup target add riscv32imc-unknown-none-elf
rustup component add rustfmt clippy
cargo install --locked just --version 1.60.0
cargo install --locked espflash --version 4.3.0
just ci
```

在仓库根目录执行。这些命令只处理本地文件，不访问串口。首次构建需要下载依赖。

| 命令 | 输出 |
| --- | --- |
| `just` | C3 Release ELF，保留调试行号 |
| `just test` | 三个 Rust 包的主机测试、NDEF 与镜像工具测试 |
| `just sim` | 用模拟事件绘制 [diagnostics.bmp](firmware/target/diagnostics.bmp)，检查启动、正常和离线三种状态 |
| `just check` | 格式、主机与目标 Clippy、单元测试、模拟器和 C3 编译 |
| `just image` | 生成合并镜像 [passport.bin](firmware/target/passport.bin) 和 [校验报告](firmware/target/passport.json) |
| `just ci` | 完整检查、打包和镜像校验，供本地及 [GitHub Actions](.github/workflows/firmware.yml) 调用 |
| `just mic-receiver` | 从 Mac 接收端源码启动前台开发模式（使用 uv） |
| `just macos-app` | 构建独立 Mac 应用及安装分发包，见 [电脑端说明](host/macos/README.md) |

## 代码导航

| 位置 | 职责 |
| --- | --- |
| [应用](firmware/src/lib.rs) · [界面](firmware/src/view.rs) | 执行自检业务、保存界面快照、处理 PCM，不依赖芯片类型 |
| [应用协议](firmware/crates/passport-core/src/lib.rs) | Application、Event、Pcm、Sample、Tile，主机和设备共用 |
| [板级运行时](firmware/crates/passport-bsp/src/board.rs) | 独占总线和 GPIO，调度外设、处理故障与重试 |
| [启动入口](firmware/src/main.rs) | CPU 时钟、应用选择及 panic 处理 |
| [主机回放](firmware/examples/simulator.rs) | 输入确定性事件，调用与真机一致的业务和绘图代码 |
| [硬件表](HARDWARE.md) · [架构与扩展](docs/architecture.md) | 引脚、时序、异常处理及扩展约定 |

## 开发新应用

在 `firmware/src/` 增加应用类型并实现 [Application](firmware/crates/passport-core/src/lib.rs)。在 [main.rs](firmware/src/main.rs) 更换传给 `passport_bsp::run` 的实例。自检可作为独立参考保留。先在 [模拟器](firmware/examples/simulator.rs) 重放业务输入，再编译设备端。

| 业务需求 | 接口 |
| --- | --- |
| 三键 | `Event::Key` 提供 Pressed、Released、LongPress。长按也会先触发 Pressed |
| 体感 | `Event::Motion` 提供三轴加速度和角速度，`MotionLost` 清除过期读数 |
| 麦克风 | `capture` 接收 320 个 i16 样本，16 kHz 单声道 |
| 喇叭 | `render` 写入已清零的 PCM 块，`volume` 返回 0–100。默认静音 |
| 显示 | `begin_frame` 固定快照，`draw` 用 embedded-graphics 画绝对坐标，`brightness` 返回 0–100 |
| NFC | 手机或外置读写器操作被动标签，详见下节 |

## 蓝牙麦克风

默认固件把设备变成自定义 BLE 麦克风与无线键鼠：广播 `Passport Mic`，Mac 接收端连接并订阅音频特征后，在 Skydive 模式按 DOWN 开关麦克风，或在自主操作模式按 DOWN 一键开启麦克风 + F14 语音输入；断线或退订后一切复位，必须重新订阅并重新开启才会再出声。麦克风关闭时，固件会将 ES8311 音频芯片写入低功耗休眠并关闭 I2S 时钟与 DMA，实现硬件级休眠；开启时再自动唤醒。音频为 16 kHz IMA-ADPCM、20 ms 独立帧带序号，经重采样写入 BlackHole 2ch 供任意应用选作系统麦克风。

```sh
"$HOME/Applications/AI Passport.app/Contents/MacOS/AI Passport" service status
```

Mac 接收端是项目源码的一部分，位于 [`host/macos`](host/macos/README.md)。分发包自带运行环境；安装后由菜单栏应用和登录服务持续运行，断线自动重连，无需手工启动开发脚本。

麦克风、蓝牙键盘和鼠标共用同一条配对加密连接。吞吐不足时设备端主动丢帧保持实时，接收端补静音。详见 [Mac 接收端说明](host/macos/README.md)。

## 设备模式、按键与设置

开机默认进入 **Skydive 模式**（不记忆上次工作模式）。所有工作模式下：**双击 OK** 在两种工作模式之间切换，**长按 OK 2 秒**进入或退出设置模块。

| 模式 | UP | DOWN | 短按 OK | 双击 OK / 长按 OK 2 秒 |
| --- | --- | --- | --- | --- |
| 1. Skydive（开机默认） | 发送 F13（走 Mac 既有快捷键映射，不自动开麦） | 开关设备麦克风（关闭即硬件休眠） | 无操作 | 切自主操作 / 进设置 |
| 2. 自主操作（空中鼠标 + 语音） | 单击：鼠标左键；双击：暂停/恢复鼠标 | 开始/结束语音会话（开麦 + F14；录音中自动暂停光标） | 发送 Return / Enter | 切 Skydive / 进设置 |
| 设置模块 | 浏览：切换项目；编辑：调大数值 | 浏览：切换项目；编辑：调小数值 | 进入/退出参数编辑并保存 | 双击禁用 / 长按 2 秒保存退出 |

- **防误触与时序**：工作模式下 OK 与自主模式 UP 的单击/双击判断窗口约 300 ms，双击或长按不会泄漏 Enter 或左键单击；自主模式按下 DOWN 先唤醒麦克风并送出前导音频再发 F14，再次按 DOWN 先保留尾帧、发 F14 停止输入法后再关闭麦克风休眠，减少首尾截字。录音结束后恢复用户原有的鼠标暂停状态，不覆盖手动暂停。
- **微信输入法前提**：若希望自主模式的 F14 语音输入使用 Passport 麦克风，请在 Mac 微信输入法设置中将麦克风选为 **BlackHole 2ch**。
- **设置模块**：支持调整**屏幕亮度**（10–100%，步长 10%，默认 40%）和**自动息屏时间**（5/10/15/20/30/60 秒，默认 10 秒），并持久化到设备 NVS（`passport_hid / ui_cfg`）。设置期间屏幕常亮，20 秒无按键操作自动保存并退出。
- **息屏与唤醒**：亮屏状态栏与设置页均显示真实电量（CW2017 每 5 秒读取；无效时显示 `--%` / `UNAVAILABLE`）。切模式、按键操作均唤醒屏幕并重置息屏计时；熄屏后的第一次按键直接执行功能并亮屏；鼠标移动不唤醒屏幕。息屏仅关闭背光显示，不中断蓝牙、空中鼠标或正在进行的录音。
- **安全关麦与硬件休眠**：切换工作模式、进入设置、蓝牙断线或接收端退订都会安全结束语音会话并关闭麦克风；重连后保持关闭。麦克风关闭期间 ES8311 进入休眠且停止 I2S 时钟与 DMA。蓝牙配对期间屏幕保持常亮，OK 优先用于配对确认。

## 空中鼠标

双击 OK 从 Skydive 模式切入 **自主操作模式** 即可使用空中鼠标。
像拿遥控器一样握持：屏幕朝上、顶端朝前，首次进入先保持静止约 1 秒完成初值校准；出现 `TRACKING` 后，左右转向控制光标左右，抬头和压头控制光标上下。
单击 UP 为鼠标左键，双击 UP 暂停/恢复光标移动（暂停期间仍可点击）；按下 DOWN 语音输入时自动暂停光标，结束后恢复原有暂停状态。

QMI8658A 以约 50 Hz 采样并附带真实微秒时间戳。应用接入 `fusion-ahrs`（六轴姿态融合 + `Bias` 持续零偏估计）：先用约 0.8 秒静止样本初始化陀螺仪零偏和重力姿态，后续运行中利用持续静止阶段（超过 3 秒）渐进修正温漂；结合估计的重力方向将角速度投影到水平/俯仰轴（轻微歪斜握持不斜漂），并加入径向死区、速度自适应平滑、非线性响应曲线及按键前后约 120 ms 抖动抑制。
切换模式后保留已学零偏并在重新进入时对齐当前重力姿态；传感器掉线、非有限读数或异常时间间隔会安全抑制位移。

鼠标使用标准蓝牙 HID，不依赖 Mac 接收端或 Karabiner。若显示 `NO MOUSE LINK`，请确认 Mac 已连接；
从旧版固件升级时，HID 报告描述已增加鼠标，Mac 可能仍缓存旧键盘信息，需要在蓝牙设置中忽略 `Passport Mic` 后重新配对。
`IMU OFFLINE` 表示未取得有效六轴样本；`HOLD STILL 1S` 表示等待初始静止校准。
Mac 接收端支持通过菜单栏「鼠标灵敏度」或命令行 `mouse get / set / reset` 经蓝牙实时调整灵敏度、死区、平滑与轴向反转，参数会写入设备 NVS 掉电保留，无需重新刷机（详见 [Mac 接收端说明](host/macos/README.md)）。

## Mac 自定义宏按钮

固件同时提供蓝牙 HID 键盘：**Skydive 模式 UP 发送 F13；自主操作模式 DOWN 配合麦克风发送 F14，短按 OK 发送 Enter**。
每次触发发送完整的按下和松开，长按不会反复执行宏。具体动作在 Mac 上配置，换动作无需重新刷机。

1. 在 Mac「系统设置 → 蓝牙」连接 `Passport Mic`。设备显示六位配对码时，核对 Mac 上的数字，按设备 OK 确认；若 Mac 要求输入设备显示的数字，则在 Mac 键盘输入并确认。
2. 在「系统设置 → 键盘 → 键盘快捷键」选择要修改的动作，双击当前快捷键，再按设备对应按键录入 F13 或 F14。支持录入快捷键的应用也可直接这样绑定。参见 [Apple 的设置说明](https://support.apple.com/en-nz/guide/mac-help/mchlp2262/27/mac/27)。
3. 要把按键映射成另一组组合键或复杂宏，可在 Mac 的按键映射工具中将 F13、F14 设为触发键。系统快捷键设置只能修改它所列出的动作，并非任意组合键转换器。
4. 只使用 F13 快捷键时无需启动 Mac 接收端。使用设备麦克风（Skydive 模式 DOWN 或自主操作模式 DOWN）时需确保菜单栏 Passport 正在接收。

设备使用稳定的蓝牙地址，在现有 NVS 分区保存最近一台 Mac 的配对信息。更换电脑或重新配对时，在 Mac 蓝牙设置中忽略旧设备后再连接。
接收程序会优先寻找已被 Mac 蓝牙键盘驱动连接的 Passport，再进行广播扫描；多台设备时用 `--list` 查看 UUID，并用 `--device UUID` 指定。
Mac 按键映射已由用户实测确认；重启重连、长时间同时使用音频和宏键仍需验收。

## NFC

官方规格确认内置 NTAG213 是被动标签，无法从 ESP32-C3 读取、改写或获知手机触碰。可在手机 NFC 写入应用中选择 URL 记录，或为支持导入原始 NDEF 的外置写入工具生成文件。

```sh
python3 scripts/tools/ndef.py https://example.com/passport passport.ndef
```

输出为单条 URI 消息，未包含 Type 2 TLV、锁定位或芯片配置。工具按 144 字节用户区预留 TLV 开销，不覆盖已有文件。写入前先读取并保存原标签内容，确认标签可写且剩余空间足够。写入后用手机重新读取核对链接。

## 官方源码与许可

- [FoloToy/ai-passport @155ab18](https://github.com/FoloToy/ai-passport/tree/155ab185987b006487be8140b56cdb06755f90ce/components/bsp) 提供引脚、按键窗口、ST7789P3 初始化表、QMI8658A 采样流程、音频参数及项目分区。保留 [MIT 许可](licenses/FoloToy-MIT)。
- [Espressif esp-bsp @850ee48](https://github.com/espressif/esp-bsp/blob/850ee485e9b03c32bc2a2bbc433dbfe98c132a6d/components/es8311/es8311.c) 与 [esp-adf @60aa07c](https://github.com/espressif/esp-adf/blob/60aa07c66bb1e2403a6172326b5d988d0522f3b9/components/esp_codec_dev/device/es8311/es8311.c) 提供 ES8311 时钟、模拟输入、增益和参考通道配置。Rust 移植限定为 16 kHz。保留 [Apache 2.0 许可](licenses/Espressif-Apache-2.0)。
- [esp-rs/esp-hal](https://github.com/esp-rs/esp-hal) 提供底层外设访问。具体版本见 [Cargo.lock](firmware/Cargo.lock)。
