#!/usr/bin/env python3
"""Carries one connection of the guest to a server of the harness.

QEMU starts this program for each connection of the guest to the address of the store of the
tests, with the connection as its standard input. It ends with the answer of the server, which
closes the connection.
"""

import argparse
import shutil
import socket
import threading


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("port", type=int, help="port of the server on this machine")
    args = parser.parse_args()
    guest = socket.socket(fileno=0)
    server = socket.create_connection(("127.0.0.1", args.port))
    with guest, server:
        asked = guest.makefile("rb", buffering=0), server.makefile("wb", buffering=0)
        threading.Thread(target=shutil.copyfileobj, args=asked, daemon=True).start()
        shutil.copyfileobj(server.makefile("rb"), guest.makefile("wb"))


main()
