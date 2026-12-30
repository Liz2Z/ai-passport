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
| `just mic-receiver` | 运行 Mac 端 BLE 麦克风接收端（需先创建 `.local/mic-venv`，见 scripts/mic/README.md） |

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

默认固件把设备变成自定义 BLE 麦克风：广播 `Passport Mic`，Mac 接收端连接并订阅音频特征后，在设备上按 OK 开麦（屏幕 ON AIR），再按 OK 静音；断线或退订后一切复位，必须重新订阅并按 OK 才会再出声。音频 16 kHz IMA-ADPCM、20 ms 独立帧带序号，经重采样写入 BlackHole 2ch 供任意应用选作系统麦克风。

```sh
python3 -m venv .local/mic-venv
.local/mic-venv/bin/pip install bleak sounddevice numpy
.local/mic-venv/bin/python scripts/mic/receiver.py   # --list 先看设备
```

限制：BLE 链路未加密；吞吐不足时设备端主动丢帧保持实时，接收端补静音。详见 [scripts/mic/README.md](scripts/mic/README.md)。设备尚未刷写验证，见验收清单。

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
