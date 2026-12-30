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

默认固件把设备变成自定义 BLE 麦克风：广播 `Passport Mic`，Mac 接收端连接并订阅音频特征后，设备切到纯麦克风模式后，短按 OK 开麦，再短按 OK 静音；断线或退订后一切复位，必须重新订阅并按 OK 才会再出声。音频 16 kHz IMA-ADPCM、20 ms 独立帧带序号，经重采样写入 BlackHole 2ch 供任意应用选作系统麦克风。

```sh
"$HOME/Applications/AI Passport.app/Contents/MacOS/AI Passport" service status
```

Mac 接收端是项目源码的一部分，位于 [`host/macos`](host/macos/README.md)。分发包自带运行环境；安装后由菜单栏应用和登录服务持续运行，断线自动重连，无需手工启动开发脚本。

麦克风与蓝牙键盘共用同一条配对加密连接。吞吐不足时设备端主动丢帧保持实时，接收端补静音。详见 [Mac 接收端说明](host/macos/README.md)。本机已验证刷入启动、蓝牙配对、接收到真实音频，以及宏键唤起 Skydive；断电重连和分发包跨电脑安装仍需验证。

## 设备模式与按键

开机进入硬件模式。**长按 OK 约 0.5 秒**按以下顺序循环，每次长按只切换一次，松开后可再次长按：

| 模式 | 屏幕 | UP / DOWN | 短按 OK |
| --- | --- | --- | --- |
| 1. 硬件状态 | 常亮，显示电量百分比、电压和亮度 | 调亮 / 调暗，每次 10%，范围 10–100% | 无操作 |
| 2. 纯麦克风 | 默认熄屏；短按后显示 `MIC ON` / `MIC OFF` 等状态约 2 秒，再熄屏 | 无操作 | 开麦 / 静音 |
| 3. 语音输入 | 常亮，显示键盘连接和按键用途 | 发送 F13 / F14，动作由 Mac 映射 | 发送 Return / Enter |

模式切换先静音，避免把上一模式的开麦状态带入下一模式。亮度在模式间保留，本次实现不写入持久存储。
短按 OK 在松开后执行；语音输入模式发送一次 Enter，长按切换不会额外发送 Enter。蓝牙配对时屏幕会点亮显示配对码，OK 优先用于配对确认。
纯麦克风模式中，接收端未订阅或音频硬件离线时，短按 OK 显示相应提示，不假报已开麦。
语音输入模式只发送键盘操作，录音由 Mac 应用所选的麦克风负责；OK 不控制设备麦克风，也不自动开麦。

电量由板上 CW2017 每 5 秒读取一次，展示芯片提供的 SOC 和电压；不根据电压估算百分比，不修改电芯参数。
芯片不应答、睡眠或读数无效时显示 `UNAVAILABLE`，不会把读取失败显示成 0%。
本机刷入后，用户已确认三种模式的实机测试正常，包括电量和电压显示、亮度调整、纯麦克风的熄屏提示，以及语音输入模式的按键操作。现有 17 项 Rust 测试、静态检查、目标编译和镜像校验也已通过；未新增或修改测试。

## Mac 自定义宏按钮

固件的语音输入模式同时提供蓝牙 HID 键盘：**UP 发送 F13，DOWN 发送 F14，短按 OK 发送 Enter**。
每次按下只发送一次完整的按下和松开，长按不会反复执行宏。具体动作在 Mac 上配置，换动作无需重新刷机。

1. 在 Mac「系统设置 → 蓝牙」连接 `Passport Mic`。设备显示六位配对码时，核对 Mac 上的数字，按设备 OK 确认；若 Mac 要求输入设备显示的数字，则在 Mac 键盘输入并确认。
2. 在「系统设置 → 键盘 → 键盘快捷键」选择要修改的动作，双击当前快捷键，再按设备 UP 或 DOWN，录入 F13 或 F14。支持录入快捷键的应用也可直接这样绑定。参见 [Apple 的设置说明](https://support.apple.com/en-nz/guide/mac-help/mchlp2262/27/mac/27)。
3. 要把按键映射成另一组组合键或复杂宏，可在 Mac 的按键映射工具中将 F13、F14 设为触发键。系统快捷键设置只能修改它所列出的动作，并非任意组合键转换器。
4. 只使用宏按钮时无需启动 Mac 接收端。使用麦克风时确保菜单栏 Passport 正在接收，设备切到纯麦克风模式，并短按 OK 开麦。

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
