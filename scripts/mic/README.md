# scripts/mic/ — Mac 端 BLE 麦克风接收端

把 AI Passport（ESP32-C3）当作 Mac 的系统麦克风。通过自定义 GATT 服务接收
16 kHz IMA-ADPCM 帧，解码后重采样到 48 kHz 写入 BlackHole 2ch，任何应用即可
选择它作为输入设备。工具不刷机、不改系统设置、不管理其他服务。

## 依赖

```bash
python3 -m venv .local/mic-venv
.local/mic-venv/bin/pip install bleak sounddevice numpy
```

依赖装在被忽略的 `.local/` 下，不进仓库。

## 使用

```bash
# 列出 BLE 与音频设备
.local/mic-venv/bin/python scripts/mic/receiver.py --list

# 常规：扫描 "Passport Mic" 并串流到 BlackHole 2ch
.local/mic-venv/bin/python scripts/mic/receiver.py

# 指定设备 / 指定输出
.local/mic-venv/bin/python scripts/mic/receiver.py --device ADDR --output "BlackHole 2ch"

# 从 Mac 侧请求停止（设备上重新按 OK 才会恢复）
.local/mic-venv/bin/python scripts/mic/receiver.py --mute
```

流程：接收端连接并订阅音频特征 → 屏幕显示 READY → 在设备上按 OK 开麦
（ON AIR）→ 再按 OK 静音。断线后所有连接内状态复位，需重新订阅并按 OK。

## 指标

接收端每约 2 秒输出本地统计，不再周期性读取设备状态。正常连续传音时，`frames` 每秒约增加 50。
`seq` 是最近收到的 16 位帧序号，`peak` 是本报告周期内解码后的最大绝对采样值。
`concealed` 统计补静音块数，`overflow` 统计本地缓冲区溢出次数。
`underruns` 包含等待按键、静音时的空缓冲回调，判断卡顿时应关注开麦期间的增量。

## 限制

- **链路未加密**：自定义 GATT 服务未启用配对加密，音频通过未加密的 BLE 连接传输，请勿在开放环境传输敏感对话。
- BLE 吞吐不足时设备端主动丢帧（保持实时性），接收端以静音隐藏。
- 若旧的 `local.esp32c3.microphone`（Wi-Fi 麦克风）服务仍在运行并写入
  同一 BlackHole 设备，可能出现混音冲突；需要时请自行停用它，本工具不会
  代停。
