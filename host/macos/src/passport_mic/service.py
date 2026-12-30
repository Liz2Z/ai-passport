"""Install and manage the bundled app as the current user's LaunchAgent."""
import json
import os
from pathlib import Path
import plistlib
import shutil
import subprocess
import sys

LABEL = "com.liz2z.ai-passport.mic"
APP_NAME = "AI Passport.app"
INSTALL = Path.home() / "Applications" / APP_NAME
DATA = Path.home() / "Library/Application Support/AI Passport"
LOGS = Path.home() / "Library/Logs/AI Passport"
PLIST = Path.home() / "Library/LaunchAgents" / f"{LABEL}.plist"
DOMAIN = f"gui/{os.getuid()}"


def launchctl(*args, check=True):
    return subprocess.run(["launchctl", *args], capture_output=True, text=True, check=check, timeout=20)


def loaded() -> bool:
    return launchctl("print", f"{DOMAIN}/{LABEL}", check=False).returncode == 0


def start() -> None:
    if not PLIST.exists():
        raise RuntimeError("Install AI Passport first (service install)")
    if not loaded():
        launchctl("bootstrap", DOMAIN, str(PLIST))
    else:
        launchctl("kickstart", f"{DOMAIN}/{LABEL}")


def stop() -> None:
    if loaded():
        launchctl("bootout", f"{DOMAIN}/{LABEL}")


def enable_login(app: Path) -> None:
    PLIST.parent.mkdir(parents=True, exist_ok=True)
    LOGS.mkdir(parents=True, exist_ok=True)
    content = {
        "Label": LABEL,
        "ProgramArguments": [str(app / "Contents/MacOS/AI Passport"), "--menu"],
        "RunAtLoad": True,
        "KeepAlive": True,
        "ThrottleInterval": 10,
        "ProcessType": "Interactive",
        "StandardOutPath": str(LOGS / "launcher.log"),
        "StandardErrorPath": str(LOGS / "launcher.log"),
        "LimitLoadToSessionType": "Aqua",
    }
    temporary = PLIST.with_suffix(".tmp")
    temporary.write_bytes(plistlib.dumps(content))
    temporary.replace(PLIST)


def bundle() -> Path:
    if not getattr(sys, "frozen", False):
        raise RuntimeError("Service installation requires the built AI Passport.app")
    app = Path(sys.executable).resolve().parents[2]
    if app.suffix != ".app":
        raise RuntimeError("Run the executable inside AI Passport.app")
    return app


def install() -> None:
    source = bundle()
    INSTALL.parent.mkdir(parents=True, exist_ok=True)
    if source != INSTALL:
        staging = INSTALL.with_name(".AI Passport.installing.app")
        if staging.exists():
            shutil.rmtree(staging)
        subprocess.run(["ditto", str(source), str(staging)], check=True)
        stop()
        previous = INSTALL.with_name(".AI Passport.previous.app")
        if previous.exists():
            shutil.rmtree(previous)
        if INSTALL.exists():
            INSTALL.rename(previous)
        try:
            staging.rename(INSTALL)
        except OSError:
            if previous.exists():
                previous.rename(INSTALL)
            raise
    else:
        stop()
    enable_login(INSTALL)
    start()
    print(f"Installed: {INSTALL}\nLogin service: {PLIST}\nLogs: {LOGS}")


def manage(action: str) -> None:
    if action == "install":
        install()
    elif action == "start":
        start()
    elif action == "stop":
        stop()
    elif action == "uninstall":
        stop()
        PLIST.unlink(missing_ok=True)
        print("Login service removed. The app and logs are retained.")
    else:
        state = launchctl("print", f"{DOMAIN}/{LABEL}", check=False)
        print(json.dumps({"installed": INSTALL.exists(), "login_enabled": PLIST.exists(),
                          "loaded": state.returncode == 0, "app": str(INSTALL), "logs": str(LOGS)}, indent=2))
        if state.returncode == 0:
            for line in state.stdout.splitlines():
                if any(word in line for word in ("state =", "pid =", "last exit code =")):
                    print(line.strip())
