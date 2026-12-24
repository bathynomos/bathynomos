#!/usr/bin/env python3
"""An https server for the checks of downloads. It writes its port, then serves until it is
killed, with the certificate and the key of the current directory."""

import ssl
from http import HTTPStatus
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

QUEST = b"the quest"


class Server(BaseHTTPRequestHandler):
    def do_GET(self) -> None:
        if self.path in ("/moved", "/plain"):
            self.send_response(HTTPStatus.FOUND)
            address = "/quest" if self.path == "/moved" else "http://localhost/quest"
            self.send_header("Location", address)
            self.end_headers()
        elif self.path == "/endless":
            self.send_response(HTTPStatus.OK)
            self.end_headers()
            for _ in range(1000):
                self.wfile.write(QUEST * 1000)
        elif self.path in ("/quest", "/whole"):
            asked = self.headers["Range"] if self.path == "/quest" else None
            start = int(asked.removeprefix("bytes=").removesuffix("-")) if asked else 0
            self.send_response(HTTPStatus.PARTIAL_CONTENT if asked else HTTPStatus.OK)
            if asked:
                end = len(QUEST)
                self.send_header("Content-Range", f"bytes {start}-{end - 1}/{end}")
            self.send_header("Content-Length", str(len(QUEST) - start))
            self.end_headers()
            self.wfile.write(QUEST[start:])
        else:
            self.send_error(HTTPStatus.NOT_FOUND)


def main() -> None:
    context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    context.load_cert_chain("certificate.pem", "key.pem")
    server = ThreadingHTTPServer(("localhost", 0), Server)
    server.socket = context.wrap_socket(server.socket, server_side=True)
    print(server.server_port, flush=True)
    server.serve_forever()


main()
