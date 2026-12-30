# FoloToy AI Passport 硬件开发速查

核对日期为 2026-12-26。依据官方产品资料与固件提交 `155ab18`，未经本机实测。用户已确认本项目使用 **Motion 版**。开发时按搭载 QMI8658A 六轴传感器设计，运行时确认采样正常后再启用体感功能。

## 整机与开发环境

| 项目 | 规格或官方固件配置 |
| --- | --- |
| 主控与存储 | ESP32-C3，8 MB Flash，无 PSRAM |
| 官方参考环境 | ESP-IDF 5.5.3，目标 `esp32c3`，默认分区为 NVS、PHY data 和单个 factory 应用，无 OTA 双分区 |
| 屏幕 | ST7789P3，240 × 320 像素，竖屏 RGB565，PWM 背光。BSP 未提供触摸、LCD MISO 或 TE 接口 |
| 输入 | UP、DOWN、OK 三键共用电阻分压电路 |
| 音频 | ES8311，麦克风与扬声器，I2S 全双工 PCM |
| 无线 | 2.4 GHz Wi-Fi、蓝牙 LE，不支持经典蓝牙。官方示例可扫描 Wi-Fi 和发送不可连接的 BLE 广播 |
| NFC | 被动 NTAG213，通过手机或外置读写器读写 NDEF，MCU 无接口 |
| 电源 | 500 mAh，CW2017 可读取电量百分比和电压，应用需兼容读取失败 |
| 体感 | 标准版无 IMU。Motion 版配备 QMI8658A 加速度计和陀螺仪 |
| 尺寸与重量 | 60 × 95 × 8.5 mm，50 g |

## 引脚与总线

表内数字为 ESP32-C3 GPIO 编号。I²C 地址均为 7 位。

| 接口 | 信号与 GPIO | 配置 |
| --- | --- | --- |
| SPI2 屏幕 | MOSI 9，SCLK 8，CS 1，DC 20 | Mode 0，RST 未分配 |
| 背光 | BL 21 | LEDC 定时器 0、通道 0，5 kHz，10 位 |
| 按键 | GPIO 0 | ADC1 通道 0，三键共用 |
| I²C0 | SDA 10，SCL 7 | ES8311 `0x18`，CW2017 `0x63`，QMI8658A `0x6A` 或 `0x6B` |
| I²S0 | MCLK 6，BCLK 5，WS 3，DOUT 2，DIN 4 | 从 MCU 看，DOUT 播放、DIN 录音，功放使能未分配 GPIO |

**屏幕时钟**　官方 BSP 及硬件开发指南使用 80 MHz。本工程初始配置为 40 MHz、SPI mode 0，等待真机验证。

## Rust 工程注意事项

- 使用 `passport_bsp::run` 集中分配引脚。GPIO18/19 保留给 USB Serial/JTAG，避免 UART0 TX 和 GPIO21 背光冲突。
- 一帧 RGB565 占 150 KiB。显示驱动按 8 行分块发送，避免全屏双缓冲。大面积更新要拆分，给音频留出轮询时间。
- 按键共用 ADC1。UP、DOWN、OK 的电压区间依次为 [0,150)、[150,447)、[447,1900) mV。连续 40 ms 确认按下，连续 120 ms 确认松开或换键。
- ES8311 与 QMI8658A 共享 100 kHz I²C。体感初始化先核对 WHO_AM_I，再复位，启用后确认连续新样本。加速度单位 g，角速度单位 °/s。
- **QMI8658A 贴片坐标系（本机 Motion 版实测，2026-12-30）**：屏幕朝上、顶端朝前（遥控器握姿）时，芯片采用右手系且相对竖屏旋转 90°、背向屏幕贴装——`+X` 朝顶端前方、`+Y` 朝右边缘、`+Z` 朝机身背面。因此平放静止时重力反力方向（世界向上）约为 `(0, 0, -1g)`；绕世界竖直轴右转对应 `+gyro.z`，压头俯仰对应 `-gyro.y`（抬头为 `+gyro.y`），右边缘下压翻滚对应 `+gyro.x`。官方资料说明不同批次 PCB 修订的轴向可能变化，换板时需实机复核。
- 官方 C 驱动和本工程 Rust API 的对应关系见 [README](README.md)。

## 官方依据

- [整机规格与 NFC](https://github.com/FoloToy/ai-passport/blob/155ab185987b006487be8140b56cdb06755f90ce/docs/hardware-design/specifications.zh_CN.md) · [硬件开发指南](https://github.com/FoloToy/ai-passport/blob/155ab185987b006487be8140b56cdb06755f90ce/docs/hardware-design/AI_HARDWARE_DEVELOPMENT_GUIDE.zh_CN.md)

- [产品与玩法社区](https://ai-passport.folotoy.cn/) → 认识 AI Passport，查阅整机尺寸、电池和外观配置。
- [硬件能力与示例范围](https://github.com/FoloToy/ai-passport/blob/155ab185987b006487be8140b56cdb06755f90ce/docs/README.zh_CN.md)
- [引脚、地址和时钟定义](https://github.com/FoloToy/ai-passport/blob/155ab185987b006487be8140b56cdb06755f90ce/components/bsp/include/bsp_pins.h)
- [显示驱动](https://github.com/FoloToy/ai-passport/blob/155ab185987b006487be8140b56cdb06755f90ce/components/bsp/src/bsp_display.c) · [构建与分区约定](https://github.com/FoloToy/ai-passport/blob/155ab185987b006487be8140b56cdb06755f90ce/AGENTS.zh_CN.md)
