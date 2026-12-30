"""Application and service-management entry point."""
import argparse
import asyncio

from . import __version__


def main():
    parser = argparse.ArgumentParser(description="AI Passport Mac companion")
    parser.add_argument("--version", action="version", version=__version__)
    parser.add_argument("--device", help="Passport's Mac Bluetooth UUID")
    parser.add_argument("--output", default="BlackHole 2ch", help="audio output device")
    parser.add_argument("--list", action="store_true", help="list devices")
    parser.add_argument("--mute", action="store_true", help="request microphone mute")
    parser.add_argument("--run", action="store_true", help="run in foreground with automatic reconnect")
    parser.add_argument("--menu", action="store_true", help="run the menu bar application (default)")
    sub = parser.add_subparsers(dest="command")
    service = sub.add_parser("service", help="manage the installed login service")
    service.add_argument("action", choices=["install", "start", "stop", "status", "uninstall"])
    mouse = sub.add_parser("mouse", help="read or tune air-mouse sensitivity over BLE")
    mouse_sub = mouse.add_subparsers(dest="mouse_action", required=True)
    mouse_sub.add_parser("get", help="show current air-mouse settings on device")
    mouse_sub.add_parser("reset", help="restore default air-mouse settings on device")
    mouse_set = mouse_sub.add_parser("set", help="update air-mouse settings (live + persisted)")
    mouse_set.add_argument("--preset", choices=["low", "medium", "high", "ultra"])
    mouse_set.add_argument("--scale", type=float, help="multiply current min/max gain")
    mouse_set.add_argument("--min-gain", type=float, help="low-speed gain (1.0..100.0 px/deg)")
    mouse_set.add_argument("--max-gain", type=float, help="high-speed gain (min..150.0 px/deg)")
    mouse_set.add_argument("--dead-zone", type=float, help="radial deadzone (0.0..10.0 deg/s)")
    mouse_set.add_argument("--accel-low", type=float, help="ramp start speed (1.0..200.0 deg/s)")
    mouse_set.add_argument("--accel-high", type=float, help="ramp end speed (deg/s)")
    mouse_set.add_argument("--smooth-slow", type=int, help="low-speed smoothing tau (0..200 ms)")
    mouse_set.add_argument("--smooth-fast", type=int, help="high-speed smoothing tau (ms)")
    mouse_set.add_argument("--invert-x", choices=["on", "off"], help="invert horizontal axis")
    mouse_set.add_argument("--invert-y", choices=["on", "off"], help="invert vertical axis")
    args = parser.parse_args()
    try:
        if args.command == "service":
            from .service import manage
            manage(args.action)
        elif args.command == "mouse":
            from .mouse_config import run_cli
            asyncio.run(run_cli(args))
        elif args.list or args.mute:
            from .receiver import async_main
            asyncio.run(async_main(args))
        else:
            from .runtime import acquire_instance, configure_logs, receive_forever
            acquire_instance()
            if args.run:
                asyncio.run(receive_forever(args))
            else:
                configure_logs()
                from .menu import run
                run(args)
    except KeyboardInterrupt:
        print("Stopped")
    except (RuntimeError, OSError, ValueError) as error:
        raise SystemExit(str(error)) from None


if __name__ == "__main__":
    main()
