#!/usr/bin/env python3
"""The latest release of Hearth as GitHub serves it, or a catalogue, for the scenarios that
download one.

QEMU starts this program for each connection of the guest to GitHub's address, with the
connection as its standard input. It answers one request, over TLS: the latest release
redirects to the files of its version, as on GitHub. The files are also those of a catalogue,
where a server without a path in its address has one, and the pages on which a player signs in to
the store of the tests.
"""

import argparse
import shutil
import socket
import ssl
from http import HTTPStatus
from http.server import BaseHTTPRequestHandler
from pathlib import Path
from urllib.parse import urlsplit

RELEASES = "/hearth-console/hearth/releases"
LATEST = f"{RELEASES}/latest/download/"
FILES = f"{RELEASES}/download/tested/"
CATALOGUE = "/.well-known/hearth/"


class Release(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"
    directory: Path

    def do_GET(self) -> None:
        self.close_connection = True
        path = urlsplit(self.path).path
        if path.startswith(LATEST):
            self.send_response(HTTPStatus.FOUND)
            self.send_header("Location", FILES + path.removeprefix(LATEST))
            self.send_header("Content-Length", "0")
            self.end_headers()
            return
        served = next((place for place in (FILES, CATALOGUE) if path.startswith(place)), None)
        file = self.directory / path.removeprefix(served or "/")
        if served is None or file.parent != self.directory or not file.is_file():
            self.send_error(HTTPStatus.NOT_FOUND)
            return
        with file.open("rb") as content:
            self.send_response(HTTPStatus.OK)
            kind = "text/html" if file.suffix == ".html" else "application/octet-stream"
            self.send_header("Content-Type", kind)
            self.send_header("Content-Length", str(file.stat().st_size))
            self.end_headers()
            shutil.copyfileobj(content, self.wfile, 1 << 20)

    def log_message(self, format: str, *args: object) -> None:
        """Says nothing: QEMU makes the connection the standard error too."""


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path, help="files of the release")
    parser.add_argument("identity", type=Path, help="certificate and key of the server, in PEM")
    args = parser.parse_args()
    Release.directory = args.directory
    context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    context.load_cert_chain(args.identity)
    with context.wrap_socket(socket.socket(fileno=0), server_side=True) as connection:
        Release(connection, "guest", None)
        connection.unwrap()


main()
