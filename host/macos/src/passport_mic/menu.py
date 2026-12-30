"""Small native menu bar application; Bluetooth/audio run on an asyncio thread."""

import objc
from AppKit import NSApplication, NSMenu, NSMenuItem, NSStatusBar, NSVariableStatusItemLength
from Foundation import NSObject, NSTimer

from . import service
from .runtime import Controller


class MenuDelegate(NSObject):
    @objc.IBAction
    def start_(self, sender):
        self.controller.start()

    @objc.IBAction
    def stop_(self, sender):
        self.controller.stop()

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
