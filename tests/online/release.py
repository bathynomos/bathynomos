#!/usr/bin/env python3
"""The latest release of BathynomOS as GitHub serves it, or a catalogue, for the scenarios that
download one.

QEMU starts this program for each connection of the guest to GitHub's address, with the
connection as its standard input. It answers one request, over TLS: the latest release
redirects to the files of its version, as on GitHub. The files are also those of a catalogue,
where a server without a path in its address has one. A request may ask for the rest of a file
from some byte, as of a download that was cut.

The file named by `--in-parts` comes at most two fifths at a time: the server then says nothing
more, so that the download is still going whenever the scenario pauses it or restarts the console.
It gives the start of the file once: only downloads that go on from where they stopped get the
whole of it.
"""

import argparse
import contextlib
import shutil
import socket
import ssl
from http import HTTPStatus
from http.server import BaseHTTPRequestHandler
from pathlib import Path
from urllib.parse import urlsplit

RELEASES = "/bathynomos/bathynomos/releases"
LATEST = f"{RELEASES}/latest/download/"
FILES = f"{RELEASES}/download/tested/"
CATALOGUE = "/.well-known/bathynomos-recipes/"


class Release(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"
    directory: Path
    in_parts: str | None
    started: Path
    """Made once the start of the file that comes in parts was asked for."""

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
        self.send_file(file)

    def send_file(self, file: Path) -> None:
        size = file.stat().st_size
        asked = self.headers.get("Range")
        start = int(asked.removeprefix("bytes=").removesuffix("-")) if asked else 0
        if start >= size:
            self.send_error(HTTPStatus.REQUESTED_RANGE_NOT_SATISFIABLE)
            return
        if file.name == self.in_parts and start == 0:
            try:
                self.started.touch(exist_ok=False)
            except FileExistsError:
                self.send_error(HTTPStatus.NOT_FOUND)
                return
        with file.open("rb") as content:
            content.seek(start)
            self.send_response(HTTPStatus.PARTIAL_CONTENT if asked else HTTPStatus.OK)
            if asked:
                self.send_header("Content-Range", f"bytes {start}-{size - 1}/{size}")
            self.send_header("Content-Type", "application/octet-stream")
            self.send_header("Content-Length", str(size - start))
            self.end_headers()
            part = size * 2 // 5
            if file.name != self.in_parts or size - start <= part:
                shutil.copyfileobj(content, self.wfile, 1 << 20)
                return
            self.wfile.write(content.read(part))
        # Until the console gives the download up, however it does.
        with contextlib.suppress(OSError):
            while self.connection.recv(1 << 12):
                pass

    def log_message(self, format: str, *args: object) -> None:
        """Says nothing: QEMU makes the connection the standard error too."""


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path, help="files of the release")
    parser.add_argument("identity", type=Path, help="certificate and key of the server, in PEM")
    parser.add_argument("--in-parts", help="name of the file that comes a part at a time")
    args = parser.parse_args()
    Release.directory = args.directory
    Release.in_parts = args.in_parts
    Release.started = args.identity.with_suffix(".started")
    context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    context.load_cert_chain(args.identity)
    with context.wrap_socket(socket.socket(fileno=0), server_side=True) as connection:
        Release(connection, "guest", None)
        # A download that was given up leaves no one to say goodbye to.
        with contextlib.suppress(OSError):
            connection.unwrap()


main()
