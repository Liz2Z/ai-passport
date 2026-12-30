"""Small native menu bar application; Bluetooth/audio run on an asyncio thread."""

import asyncio
import threading

import objc
from AppKit import NSApplication, NSMenu, NSMenuItem, NSStatusBar, NSVariableStatusItemLength
from Foundation import NSObject, NSTimer

from . import service
from .mouse_config import PRESETS, write_mouse_config
from .runtime import Controller

MOUSE_PRESET_LABELS = [
    ("低（8–18）", "low"),
    ("中 · 默认（12–30）", "medium"),
    ("高（18–45）", "high"),
    ("超高（26–65）", "ultra"),
]


class MenuDelegate(NSObject):
    @objc.IBAction
    def start_(self, sender):
        self.controller.start()

    @objc.IBAction
    def stop_(self, sender):
        self.controller.stop()

    @objc.IBAction
    def mousePreset_(self, sender):
        preset = str(sender.representedObject())
        label = str(sender.title())
        device = self.controller.args.device
        self.controller.set_status(f"正在设置鼠标灵敏度：{label}…")

        def apply():
            try:
                asyncio.run(write_mouse_config(PRESETS[preset], device))
                self.controller.set_status(f"鼠标灵敏度已设为：{label}")
            except Exception as error:
                print(f"mouse preset {preset}: {error}", flush=True)
                self.controller.set_status(f"鼠标设置失败：{error}")

        threading.Thread(target=apply, daemon=True).start()

    @objc.IBAction
    def login_(self, sender):
        if service.PLIST.exists():
            # Keep this app running, but remove automatic launch next login.
            service.PLIST.unlink()
        else:
            service.enable_login(service.bundle())

    @objc.IBAction
    def logs_(self, sender):
        from AppKit import NSWorkspace
        NSWorkspace.sharedWorkspace().openFile_(str(service.LOGS))

    @objc.IBAction
    def quit_(self, sender):
        self.controller.stop()
        if service.loaded():
            service.stop()
        NSApplication.sharedApplication().terminate_(None)

    def refresh_(self, timer):
        self.status_item.setTitle_(self.controller.snapshot()[:80])
        self.login_item.setState_(1 if service.PLIST.exists() else 0)


def run(args):
    app = NSApplication.sharedApplication()
    app.setActivationPolicy_(1)  # accessory app, no Dock icon
    delegate = MenuDelegate.alloc().init()
    delegate.controller = Controller(args)
    delegate.bar = NSStatusBar.systemStatusBar().statusItemWithLength_(NSVariableStatusItemLength)
    delegate.bar.button().setTitle_("Passport")
    menu = NSMenu.alloc().init()
    delegate.status_item = NSMenuItem.alloc().initWithTitle_action_keyEquivalent_("正在启动…", None, "")
    delegate.status_item.setEnabled_(False)
    menu.addItem_(delegate.status_item)

    mouse_menu = NSMenu.alloc().init()
    for title, key in MOUSE_PRESET_LABELS:
        preset_item = NSMenuItem.alloc().initWithTitle_action_keyEquivalent_(title, "mousePreset:", "")
        preset_item.setTarget_(delegate)
        preset_item.setRepresentedObject_(key)
        mouse_menu.addItem_(preset_item)
    mouse_root = NSMenuItem.alloc().initWithTitle_action_keyEquivalent_("鼠标灵敏度", None, "")
    menu.setSubmenu_forItem_(mouse_menu, mouse_root)
    menu.addItem_(mouse_root)

    for title, action in [("开始接收", "start:"), ("停止接收", "stop:"),
                          ("登录时启动", "login:"), ("打开日志目录", "logs:"), ("退出", "quit:")]:
        item = NSMenuItem.alloc().initWithTitle_action_keyEquivalent_(title, action, "")
        item.setTarget_(delegate)
        menu.addItem_(item)
        if action == "login:":
            delegate.login_item = item
    delegate.bar.setMenu_(menu)
    delegate.timer = NSTimer.scheduledTimerWithTimeInterval_target_selector_userInfo_repeats_(
        1.0, delegate, "refresh:", None, True)
    delegate.controller.start()
    app.run()
