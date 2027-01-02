"""Starts the install scenario again and again, and looks into the machine when a start hangs."""
import json, os, re, shutil, signal, socket, subprocess, sys, time

MINUTES = float(sys.argv[1])
# Seconds for which the USB drive answers nothing once the initrd runs, one after the other.
STALLS = [float(stall) for stall in sys.argv[2:]]
RESULTS = "out/vm/starts"
HANG = 300 if STALLS else 90
STARTED = b"\x1b]3008;start="


def qmp(commands):
    s = socket.socket(socket.AF_UNIX)
    s.settimeout(300)
    s.connect(RESULTS + "/qmp.sock")
    f = s.makefile("rw")
    f.readline()

    def run(name, **arguments):
        f.write(json.dumps({"execute": name, "arguments": arguments}) + "\n")
        f.flush()
        while True:
            answer = json.loads(f.readline())
            if "event" not in answer:
                return answer.get("return", answer)

    run("qmp_capabilities")
    return [
        run(c[0], **c[1]) if isinstance(c, tuple) else run("human-monitor-command", **{"command-line": c})
        for c in commands
    ]


def look(name):
    out = f"out/hangs/{name}"
    os.makedirs(out, exist_ok=True)
    questions = []
    for _ in range(5):
        questions += ["info registers -a"]
    questions += ["info usb", "info block", "info blockstats", "info pci", "info irq", "info status"]
    with open(out + "/monitor.txt", "w") as f:
        for question, answer in zip(questions, qmp(questions)):
            f.write(f"== {question}\n{answer}\n")
            time.sleep(0.2)
    dump = os.path.abspath(out + "/memory.elf")
    print(qmp([("dump-guest-memory", {"paging": False, "protocol": "file:" + dump})]), flush=True)
    data = open(dump, "rb").read()
    words = re.compile(rb"[\x20-\x7e]{12,}")
    with open(out + "/words.txt", "wb") as f:
        for m in words.finditer(data):
            if re.search(rb"usb|nvme|scsi|systemd|sd[a-z]\b|hung|stall|BUG|lockup|timed out|Expecting|Starting|Finished|udev", m.group()):
                f.write(b"%x " % m.start() + m.group()[:400] + b"\n")
    subprocess.run(["zstd", "-q", "-T0", "--rm", dump], check=True)
    for file in ("serial.log", "journal.txt", "qemu.log", "resets.log"):
        if os.path.exists(f"{RESULTS}/{file}"):
            shutil.copy(f"{RESULTS}/{file}", out)


end = time.time() + MINUTES * 60
count = hangs = 0
while time.time() < end and hangs < 3 and (not STALLS or count < len(STALLS)):
    stall = STALLS[count] if STALLS else 0
    stalled = released = None
    shutil.rmtree(RESULTS, ignore_errors=True)
    run = subprocess.Popen(
        ["target/debug/xtask", "vm", "--twin", "tv-1080p", "--scenario", "install", "--label", "starts",
         "--payload", "out/payload", "--timeout", "600"],
        stdout=open("out/starts.log", "w"), stderr=subprocess.STDOUT, start_new_session=True)
    began = first = None
    state = "ended"
    while run.poll() is None:
        try:
            serial = open(RESULTS + "/serial.log", "rb").read()
        except FileNotFoundError:
            time.sleep(0.2)
            continue
        began = began or time.time()
        starts = serial.count(STARTED)
        if starts and not first:
            first = time.time() - began
            if stall:
                print(qmp(["block_set_io_throttle usb-drive 1 0 0 0 0 0"]), flush=True)
                stalled = time.time()
        if stalled and not released and time.time() - stalled > stall:
            print(qmp(["info blockstats", "block_set_io_throttle usb-drive 0 0 0 0 0 0"]), flush=True)
            released = time.time()
        if starts >= 2:
            state = "started"
            break
        if time.time() - (released or began) > HANG:
            state = "HANG"
            break
        time.sleep(0.2)
    count += 1
    took = time.time() - began if began else 0
    print(f"{count}: {state} stall {stall:.0f} s, first {first or 0:.1f} s, system {took:.1f} s", flush=True)
    if state == "HANG":
        hangs += 1
        look(f"{count}")
    if state == "ended":
        print(open("out/starts.log").read()[-3000:], flush=True)
        if count > 2:
            sys.exit(1)
    try:
        os.killpg(run.pid, signal.SIGKILL)
    except ProcessLookupError:
        pass
    run.wait()
print(f"{hangs} hangs in {count} starts", flush=True)
