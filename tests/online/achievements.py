#!/usr/bin/env python3
"""RetroAchievements as the console knows it, for the scenario that unlocks an achievement.

QEMU starts this program for each connection of the guest to the service's address, with the
connection as its standard input. It answers one request, over TLS: an account, the test game
with two achievements written for it, and their pictures. What the account unlocked is a file for
each achievement, beside the certificate.
"""

import argparse
import contextlib
import json
import socket
import ssl
import struct
import zlib
from hashlib import md5
from http import HTTPStatus
from http.server import BaseHTTPRequestHandler
from pathlib import Path
from urllib.parse import parse_qs

USER = "Ada"
PASSWORD = "add"
TOKEN = "secret"
GAME = 1
CASUAL = "0"

# The test game counts the presses of its buttons in the save, where the service's map of a Game
# Boy Advance has it.
PRESSES = "0xX04800c"
ACHIEVEMENTS = {
    1: ("First Press", "Press a button.", f"{PRESSES}>=1", (212, 160, 60)),
    2: ("A Thousand Presses", "Press buttons a lot.", f"M:{PRESSES}>=1000", (70, 130, 180)),
}


def picture(colour: tuple[int, int, int]) -> bytes:
    """A PNG of one colour, of the size of the service's pictures."""

    def chunk(kind: bytes, data: bytes) -> bytes:
        checksum = zlib.crc32(kind + data)
        return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", checksum)

    side = 64
    lines = (b"\0" + bytes(colour) * side) * side
    header = struct.pack(">IIBBBBB", side, side, 8, 2, 0, 0, 0)
    return (
        b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", header)
        + chunk(b"IDAT", zlib.compress(lines))
        + chunk(b"IEND", b"")
    )


PICTURES = {f"/Badge/{id}.png": picture(colour) for id, (*_, colour) in ACHIEVEMENTS.items()}


class Service(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"
    digest: str
    """What the service knows the game by."""
    unlocked: Path
    """The start of the name of the files that tell what the account unlocked."""

    def do_GET(self) -> None:
        content = PICTURES.get(self.path)
        if content is None:
            self.send_error(HTTPStatus.NOT_FOUND)
        else:
            self.answer(HTTPStatus.OK, "image/png", content)

    def do_POST(self) -> None:
        body = self.rfile.read(int(self.headers["Content-Length"])).decode()
        asked = {name: values[0] for name, values in parse_qs(body).items()}
        if self.path != "/dorequest.php":
            self.refuse(HTTPStatus.NOT_FOUND, "not_found")
        elif asked.get("r") == "login2":
            if asked.get("u", "").lower() == USER.lower() and asked.get("p") == PASSWORD:
                self.give(User=USER, Token=TOKEN)
            else:
                self.refuse(HTTPStatus.UNAUTHORIZED, "invalid_credentials")
        elif (asked.get("u"), asked.get("t")) != (USER, TOKEN):
            self.refuse(HTTPStatus.UNAUTHORIZED, "invalid_credentials")
        else:
            self.answer_player(asked)

    def answer_player(self, asked: dict[str, str]) -> None:
        match asked["r"]:
            case "achievementsets" if asked["m"] == self.digest:
                achievements = [
                    {
                        "ID": id,
                        "Title": title,
                        "Description": description,
                        "Flags": 3,
                        "MemAddr": condition,
                        "BadgeName": str(id),
                    }
                    for id, (title, description, condition, _) in ACHIEVEMENTS.items()
                ]
                self.give(Sets=[{"GameId": GAME, "Achievements": achievements}])
            case "unlocks":
                self.give(UserUnlocks=[id for id in ACHIEVEMENTS if self.record(id).exists()])
            case "awardachievement" if self.is_signed(asked) and int(asked["a"]) in ACHIEVEMENTS:
                id = int(asked["a"])
                self.record(id).touch()
                self.give(AchievementID=id)
            case _:
                self.refuse(HTTPStatus.NOT_FOUND, "not_found")

    def record(self, id: int) -> Path:
        return self.unlocked.with_name(f"{self.unlocked.name}-{id}")

    def is_signed(self, asked: dict[str, str]) -> bool:
        id, age = asked["a"], asked.get("o")
        signed = f"{id}{USER}{CASUAL}" + (f"{id}{age}" if age else "")
        signature = md5(signed.encode()).hexdigest()
        return (asked["m"], asked["h"], asked["v"]) == (self.digest, CASUAL, signature)

    def give(self, **fields: object) -> None:
        self.answer_json(HTTPStatus.OK, {"Success": True, **fields})

    def refuse(self, status: HTTPStatus, code: str) -> None:
        self.answer_json(status, {"Success": False, "Status": status, "Code": code})

    def answer_json(self, status: HTTPStatus, fields: dict[str, object]) -> None:
        self.answer(status, "application/json", json.dumps(fields).encode())

    def answer(self, status: HTTPStatus, kind: str, content: bytes) -> None:
        self.close_connection = True
        self.send_response(status)
        self.send_header("Content-Type", kind)
        self.send_header("Content-Length", str(len(content)))
        self.end_headers()
        self.wfile.write(content)

    def log_message(self, format: str, *args: object) -> None:
        """Says nothing: QEMU makes the connection the standard error too."""


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("game", type=Path, help="the test game")
    parser.add_argument("identity", type=Path, help="certificate and key of the server, in PEM")
    args = parser.parse_args()
    Service.digest = md5(args.game.read_bytes()).hexdigest()
    Service.unlocked = args.identity.with_suffix(".unlocked")
    context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    context.load_cert_chain(args.identity)
    with context.wrap_socket(socket.socket(fileno=0), server_side=True) as connection:
        Service(connection, "guest", None)
        with contextlib.suppress(OSError):
            connection.unwrap()


main()
