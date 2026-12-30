# AI Passport Mac 接收端

这是 AI Passport 的正式电脑端组件，源码位于 `src/passport_mic/`。
它与设备固件一起构建和分发，不依赖源码目录、系统 Python 或开发者的虚拟环境。

## 安装和日常使用

1. 下载与你的 Mac 芯片对应的 `ai-passport-macos-*.zip`，解压。
2. 双击 `Install.command`。应用安装到 `~/Applications/AI Passport.app`，同时注册当前用户的登录服务，无需管理员密码。
3. 首次启动时允许 **AI Passport** 使用蓝牙，在 Mac 蓝牙设置中配对 `Passport Mic`。
4. 菜单栏出现 **Passport**，可查看连接状态、开始/停止接收、打开日志和控制登录启动。
5. 安装好 BlackHole 2ch 后，设备长按 OK 切到 **纯麦克风** 模式，再短按 **OK** 开麦、静音；需要录音的应用选择 **BlackHole 2ch** 作为麦克风。

BlackHole 是独立的虚拟音频驱动，本应用不静默安装它。仅使用蓝牙宏键无需启动接收端。
接收端断线后每 5 秒尝试重连；重连后必须重新按 OK，不能自动开麦。
设备的语音输入模式中，UP 和 DOWN 发送 F13、F14，短按 OK 发送 Enter，与接收端的启停独立。硬件模式用这两个键调亮度，纯麦克风模式忽略这两个键。
第四个空中鼠标模式用转动控制光标，UP/DOWN 单击左右键，短按 OK 暂停或恢复移动；这个模式直接使用 Mac 的标准蓝牙 HID 驱动，无需接收端。升级后若 Mac 仍只识别键盘，可忽略 `Passport Mic` 后重新配对。

应用双击即可运行，也可在菜单栏选择“退出”。退出会停止本次登录服务，不删除登录启动配置。
取消勾选“登录时启动”可取消以后自动启动；点击“停止接收”只暂停蓝牙音频，不退出应用。

## 状态与日志

菜单栏显示“已连接 · 按 OK 开麦”（需先在设备上切到纯麦克风模式）或“正在接收麦克风音频”等状态。
日志只包含连接、错误和音频计数，不保存原始音频，位于 `~/Library/Logs/AI Passport/`。
应用启动时轮换超过 2 MiB 的接收日志。首次安装前的旧 Python 接收进程需要先退出，避免重复写入音频设备。

可直接用安装后的可执行文件管理服务或实时调节空中鼠标参数（立即生效并持久化到设备 NVS）：

```sh
"$HOME/Applications/AI Passport.app/Contents/MacOS/AI Passport" service status
"$HOME/Applications/AI Passport.app/Contents/MacOS/AI Passport" service stop
"$HOME/Applications/AI Passport.app/Contents/MacOS/AI Passport" service start
"$HOME/Applications/AI Passport.app/Contents/MacOS/AI Passport" service uninstall

# 查看/调整空中鼠标灵敏度（也可在菜单栏「鼠标灵敏度」切换预设档位）
"$HOME/Applications/AI Passport.app/Contents/MacOS/AI Passport" mouse get
"$HOME/Applications/AI Passport.app/Contents/MacOS/AI Passport" mouse set --preset high
"$HOME/Applications/AI Passport.app/Contents/MacOS/AI Passport" mouse set --min-gain 16 --max-gain 40 --dead-zone 0.6
"$HOME/Applications/AI Passport.app/Contents/MacOS/AI Passport" mouse set --scale 1.3
"$HOME/Applications/AI Passport.app/Contents/MacOS/AI Passport" mouse reset
```

`uninstall` 只移除登录服务，保留应用和日志。服务定义位于
`~/Library/LaunchAgents/com.liz2z.ai-passport.mic.plist`，使用安装后的应用路径。

## 开发与构建

使用 uv 管理 Python 3.14 构建环境，运行依赖和打包依赖固定在 `uv.lock`。

```sh
uv sync --project host/macos --locked --group build --python 3.14
uv run --project host/macos --locked python -m passport_mic --run
uv run --project host/macos --locked python -m passport_mic --list
python3 scripts/ops/build_macos.py
```

根目录 `just macos-app` 等价于最后一条命令。开发模式不注册登录服务。
`--device UUID` 可指定多台设备中的一台，`--output NAME` 可指定其他音频输出。

构建产物位于 `dist/`，每个压缩包包含应用、自带的 Python/原生依赖、安装入口和本说明。
GitHub Actions 在 Apple Silicon 与 Intel Mac 上分别构建；`v*` 标签的流水线将固件和两种 Mac 安装包上传到同一 GitHub Release。
本机只能直接验证当前架构的构建。未提供 Apple Developer 签名和公证，跨电脑分发时可能触发 Gatekeeper；正式公开发布仍需接入签名和公证。

BLE 连接使用设备配对加密。接收程序通过 CoreBluetooth 复用已由 Mac 键盘驱动连接的设备；
这一小段适配使用 Bleak 后端接口，因此固定 Bleak 版本为 3.1.0。
