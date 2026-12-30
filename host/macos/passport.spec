# Build with: python -m PyInstaller --noconfirm passport.spec
from pathlib import Path
import tomllib

root = Path(SPECPATH)
version = tomllib.loads((root / "pyproject.toml").read_text())["project"]["version"]
a = Analysis(
    [str(root / "entry.py")],
    pathex=[str(root / "src")],
    hiddenimports=[
        "passport_mic.menu",
        "passport_mic.macos",
        "passport_mic.mouse_config",
        "AppKit",
        "Foundation",
    ],
    excludes=["tkinter", "pytest"],
)
pyz = PYZ(a.pure)
exe = EXE(pyz, a.scripts, [], exclude_binaries=True, name="AI Passport", console=True)
collection = COLLECT(exe, a.binaries, a.datas, name="AI Passport")
app = BUNDLE(
    collection,
    name="AI Passport.app",
    bundle_identifier="com.liz2z.ai-passport.mic",
    version=version,
    info_plist={
        "CFBundleDisplayName": "AI Passport",
        "CFBundleShortVersionString": version,
        "LSUIElement": True,
        "LSMultipleInstancesProhibited": True,
        "NSBluetoothAlwaysUsageDescription": "接收你配对的 AI Passport 麦克风音频。仅按设备 OK 开麦后传输。",
        "NSBluetoothPeripheralUsageDescription": "连接 AI Passport 蓝牙麦克风。",
        "NSHighResolutionCapable": True,
    },
)
