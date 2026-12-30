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
    args = parser.parse_args()
    try:
        if args.command == "service":
            from .service import manage
            manage(args.action)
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
    except (RuntimeError, OSError) as error:
        raise SystemExit(str(error)) from None


if __name__ == "__main__":
    main()
