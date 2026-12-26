# 运行时与应用边界

## 所有权

`passport-core` 只依赖 embedded-graphics。应用依赖 core，设备构建额外链接 `passport-bsp`。板级层持有 I²C、SPI、ADC、LEDC、I²S 和 DMA。应用回调只能访问事件、PCM 块或当前屏幕条带。固件不启用堆分配器。各包的 Rust 源文件禁止使用 unsafe，外设寄存器和 DMA 依赖 esp-hal 的实现。

硬件变更先核对 [引脚表](../HARDWARE.md) 和 [启动代码](../firmware/crates/passport-bsp/src/board.rs)。新 I²C 外设使用板级层的同一总线，并通过泛型 embedded-hal I²C 接口编写可模拟的驱动。示例见 [QMI8658A](../firmware/crates/passport-bsp/src/motion.rs) 和 [模拟总线](../firmware/crates/passport-bsp/src/tests.rs)。

## 调度和时序

单线程协作式运行。每轮依次处理音频、按键、体感、定时事件以及至多一个屏幕条带，最后延迟 1 ms。采样间隔是目标值，SPI、I²C 和应用回调耗时都会引入抖动。Tick 携带单调毫秒值，延迟后不会集中补发。业务定时按时间差计算。

- [音频](../firmware/crates/passport-bsp/src/audio.rs) 每块 20 ms，I²S 左右各 16 位，每方向 3 × 1280 字节。RX 仅取第一声道，TX 复制到两声道。DMA 容量约 60 ms，回调应在下一块到达前结束。不得在回调内等待网络、写 Flash 或长时间休眠。
- [按键](../firmware/crates/passport-core/src/input.rs) 连续 40 ms 确认按下，松开或换键等待 120 ms。换键先释放旧键，再报告新键。连续按住 500 ms 触发一次长按。需要区分短按与长按的业务应在 Released 时判断此前是否出现 LongPress。
- [体感](../firmware/crates/passport-core/src/health.rs) 每 20 ms 尝试读取。读数据前后比较时间戳，跨帧重试一次。连续三份新读数后才发事件。超过 200 ms 无新数据时发送一次 MotionLost。恢复后重新确认。
- [显示](../firmware/crates/passport-core/src/screen.rs) 使用一个 240 × 8 × 2 字节缓冲。屏幕坐标在所有条带中一致。首帧完成后开启背光。应用在 begin_frame 返回 true 时冻结快照，每帧 draw 被调用 40 次。重复绘制必须无副作用。视图未变化时返回 false，跳过整帧 SPI 传输。实际变化会触发整帧分块重绘。

## 故障处理

| 情形 | 处理方式 |
| --- | --- |
| ES8311 配置失败 | 音频离线，丢弃输入并输出静音，250 ms 起指数退避，最长 4 s |
| DMA 轮询或启动失败 | 释放传输对象、清零播放区，退避后重启。等待期间继续处理非音频业务 |
| 体感缺失或型号不符 | 禁用体感至下次启动。未知 ID 不执行写操作。启用写入失败时尝试关闭传感器 |
| 体感读取错误 | 暂停读取 500 ms，恢复后重新确认样本。未实现硬件总线复位 |
| 屏幕初始化错误 | 通过 USB 输出错误，其余服务继续。运行时 SPI 错误重试当前条带 |
| 配置不合法或 panic | 打印故障并停机，需人工复位。无自动回滚分区 |

READY 表示配置写入成功，无法证明实际音质、喇叭接线或麦克风灵敏度。LCD 未连接 MISO，SPI 发送成功也无法确认画面。当前没有休眠、电源管理、网络或 OTA 服务。
