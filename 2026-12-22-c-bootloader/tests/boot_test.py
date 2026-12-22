"""Boots images in QEMU and reads the results from COM1, the VGA text memory and QEMU's exit status."""
import json, os, re, shutil, socket, struct, subprocess, sys, tempfile, time, zlib
from concurrent.futures import ThreadPoolExecutor

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
BUILD = os.path.join(ROOT, "build")
QEMU = os.environ.get("QEMU", "qemu-system-i386")
TMP = tempfile.mkdtemp(prefix="boot-")
TIMEOUT = float(os.environ.get("BOOT_TIMEOUT", 25))
PASSED = "kernel: all checks passed"
EXIT_OK, EXIT_KERNEL_BAD = 0x21, 0x23  # (0x10 << 1) | 1, (0x11 << 1) | 1


def build(name):
    return os.path.join(BUILD, name)


def image(name, stage2="stage2.bin", kernel=None, cmdline="qemu-exit", edit=None):
    """Makes an image; edit(bytearray) can then damage it. Returns its path."""
    path = os.path.join(TMP, name + ".img")
    subprocess.run([build("mkimage"), build("stage1.bin"), build(stage2), kernel or build("kernel.elf"), path,
                    cmdline], check=True, stdout=subprocess.DEVNULL)
    if edit:
        with open(path, "rb") as f:
            data = bytearray(f.read())
        edit(data)
        with open(path, "wb") as f:
            f.write(data)
    return path


def layout(path):
    """(stage 2 sectors, kernel LBA, kernel size)"""
    with open(path, "rb") as f:
        d = f.read(1024)
    return (struct.unpack_from("<H", d, 438)[0],) + struct.unpack_from("<II", d, 512 + 8)


def hdd(path):
    return ["-drive", f"file={path},format=raw"]


def floppy(path):
    return ["-drive", f"file={path},format=raw,if=floppy", "-boot", "a"]


def failing(path, sector, once):
    """A hard disk whose reads of one sector fail, once or always."""
    return ["-drive", "if=ide,rerror=report,driver=raw,file.driver=blkdebug,file.image.driver=file,"
            f"file.image.filename={path},file.inject-error.0.event=read_aio,file.inject-error.0.errno=5,"
            f"file.inject-error.0.sector={sector},file.inject-error.0.once={'on' if once else 'off'}"]


class Result:
    def __init__(self, serial, screen, status):
        self.serial, self.screen, self.status = serial, screen, status


def boot(args, until=None, qemu=QEMU):
    """Runs QEMU until it exits by itself, or until the text `until` is on the screen."""
    work = tempfile.mkdtemp(dir=TMP)
    serial, vga, sock = (os.path.join(work, n) for n in ("serial", "vga", "qmp"))
    p = subprocess.Popen([qemu, "-display", "none", "-no-reboot", "-net", "none", "-serial", f"file:{serial}",
                          "-device", "isa-debug-exit,iobase=0xf4", "-qmp", f"unix:{sock},server=on,wait=off", *args],
                         stdin=subprocess.DEVNULL, stderr=subprocess.PIPE, text=True)
    screen, deadline = "", time.time() + TIMEOUT
    try:
        if until is None:
            p.wait(TIMEOUT)
        else:
            while not os.path.exists(sock) and p.poll() is None and time.time() < deadline:
                time.sleep(0.05)
            with socket.socket(socket.AF_UNIX) as s:
                s.settimeout(TIMEOUT)
                s.connect(sock)
                f = s.makefile("rw")
                f.readline()

                def call(**msg):
                    f.write(json.dumps(msg) + "\n")
                    f.flush()
                    while "event" in (reply := json.loads(f.readline())):
                        pass
                    if "error" in reply:
                        raise RuntimeError(reply)

                call(execute="qmp_capabilities")
                while until not in screen and time.time() < deadline:
                    time.sleep(0.1)
                    call(execute="pmemsave", arguments={"val": 0xB8000, "size": 4000, "filename": vga})
                    with open(vga, "rb") as v:
                        text = v.read()[::2].decode("cp437")
                    screen = "\n".join(text[i:i + 80].rstrip() for i in range(0, 2000, 80))
    except subprocess.TimeoutExpired:
        pass
    finally:
        status = p.poll()
        if status is None:
            p.kill()
        err = p.communicate()[1]
    try:
        with open(serial, encoding="latin-1") as f:
            text = f.read().replace("\r", "")
    except FileNotFoundError:
        text = ""
    return Result(text + (f"\n[qemu] {err}" if err else ""), screen, status)


def check(cond, r):
    if not cond:
        raise AssertionError(f"status={r.status}\n--- serial\n{r.serial}\n--- screen\n{r.screen}")


def expect(r, *texts, status=EXIT_OK):
    for t in texts + ((PASSED,) if status == EXIT_OK else ()):
        check(t in r.serial, r)
    check(r.status == status, r)


def refused(args, message, **kw):
    """The loader must stop with this message and never reach the kernel."""
    r = boot(args, until=message, **kw)
    check(message in r.screen and "hello from C" not in r.serial, r)
    return r


def test_hard_disk():
    path = image("hdd")
    r = boot(hdd(path))
    expect(r, "disk: drive 0x80, LBA reads", ".data intact, .bss zeroed", 'command line "qemu-exit"', "127 MiB usable")


def test_floppy_uses_chs():
    r = boot(floppy(image("fd")))
    expect(r, "disk: drive 0x0, CHS reads, 18 sectors per track, 2 heads")


def test_big_kernel_hard_disk():
    expect(boot(hdd(image("big", kernel=build("kernel-big.elf")))), "kernel: 12")


def test_big_kernel_floppy():
    expect(boot(floppy(image("bigfd", kernel=build("kernel-big.elf")))), "CHS reads")


def test_usb_stick():
    path = image("usb")
    r = boot(["-drive", f"file={path},format=raw,if=none,id=u", "-device", "qemu-xhci",
              "-device", "usb-storage,drive=u"])
    expect(r)


def test_ahci():
    expect(boot(["-machine", "q35", *hdd(image("q35"))]), "LBA reads")


def test_more_than_4_gib():
    r = boot(["-m", "5G", *hdd(image("5g"))], qemu=shutil.which("qemu-system-x86_64") or QEMU)
    expect(r, "0000000100000000-000000017fffffff usable", "5119 MiB usable")


def test_screen_shows_the_same():
    # no qemu-exit, so the machine stays up and the screen can be read
    r = boot(hdd(image("screen", cmdline="a b=c")), until=PASSED)
    check("loader: stage 2 running" in r.screen and 'command line "a b=c"' in r.screen, r)
    check(r.status is None, r)


def test_a20_bios():
    expect(boot(hdd(image("a1", stage2="stage2-a20-1.bin"))), "A20 is off", "enabled by the BIOS")


def test_a20_keyboard_controller():
    expect(boot(hdd(image("a2", stage2="stage2-a20-2.bin"))), "A20 is off", "enabled by the keyboard controller")


def test_a20_port_92():
    expect(boot(hdd(image("a3", stage2="stage2-a20-3.bin"))), "A20 is off", "enabled by port 0x92")


def test_bios_scribbles_over_the_parameter_block():
    def edit(d):
        d[3:90] = b"\xFF" * 87
    expect(boot(hdd(image("bpb", edit=edit))))


def test_started_at_07c0_0000_with_junk():
    with open(build("chain.bin"), "rb") as f:
        chain = f.read()

    def edit(d):
        for lba in (18 + 17, 63 + 17):  # head 1, sector 18 on a floppy and on a hard disk
            assert not any(d[lba * 512:(lba + 1) * 512])
            d[lba * 512:(lba + 1) * 512] = d[:512]
        d[:512] = chain
    path = image("chain", edit=edit)
    expect(boot(hdd(path)))
    expect(boot(floppy(path)), "CHS reads")


def test_read_error_once_in_stage1():
    expect(boot(failing(image("e1"), 5, True)))


def test_read_error_once_in_stage2():
    path = image("e2")
    lba = layout(path)[1]
    expect(boot(failing(path, lba + 2, True)), f"disk: retrying at sector {lba}")


def test_read_error_always_in_stage1():
    refused(failing(image("e3"), 5, False), "stage1: disk read error")


def test_read_error_always_in_stage2():
    path = image("e4")
    r = refused(failing(path, layout(path)[1], False), "loader: can't read the kernel")
    check(r.serial.count("retrying") == 3, r)


def test_damaged_stage2():
    def edit(d):
        d[512 + 3000] ^= 0x10
    refused(hdd(image("s2", edit=edit)), "stage1: stage 2 is damaged")


def test_missing_stage2():
    def edit(d):
        d[512:] = bytes(len(d) - 512)
    refused(hdd(image("s2z", edit=edit)), "stage1: stage 2 is damaged")


def test_damaged_kernel():
    path = image("k")
    _, lba, size = layout(path)
    with open(path, "r+b") as f:
        f.seek(lba * 512 + size - 1)
        last = f.read(1)[0]
        f.seek(-1, 1)
        f.write(bytes([last ^ 1]))
    refused(hdd(path), "loader: kernel is damaged: CRC-32 mismatch")


def test_not_a_kernel():
    other = os.path.join(TMP, "text")
    with open(other, "w") as f:
        f.write("this is not a kernel " * 50)
    refused(hdd(image("t", kernel=other)), "loader: can't load the kernel: not an ELF file")
    refused(hdd(image("t64", kernel=build("mkimage"))), "can't load the kernel: not a 32-bit x86 ELF file")


def test_too_little_memory():
    refused(["-m", "8", *hdd(image("m8"))], "loader: not enough memory")


def test_mkimage():
    path = image("mk")
    sectors, lba, size = layout(path)
    with open(path, "rb") as f:
        d = f.read()
    with open(build("kernel.elf"), "rb") as f:
        kernel = f.read()
    assert len(d) == 1440 * 1024 and d[510:512] == b"\x55\xAA"
    assert lba == 1 + sectors and d[lba * 512:lba * 512 + size] == kernel
    assert struct.unpack_from("<I", d, 512 + 16)[0] == zlib.crc32(kernel)
    assert sum(struct.unpack_from(f"<{sectors * 256}H", d, 512)) % 65536 == 0
    boot_flag, kind, first, count = struct.unpack_from("<B3xB3xII", d, 446)
    assert (boot_flag, kind, first, count) == (0x80, 0xDA, 1, len(d) // 512 - 1)
    for args in (["x" * 64], None):
        cmd = [build("mkimage"), build("stage1.bin"), build("stage2.bin"), build("kernel.elf"), path + "2"]
        if args is None:
            cmd[1], args = build("stage2.bin"), []
        assert subprocess.run(cmd + args, stderr=subprocess.DEVNULL).returncode == 1
        assert not os.path.exists(path + "2")


def run(test):
    start = time.time()
    try:
        test[1]()
        return test[0], None, time.time() - start
    except Exception as e:
        return test[0], f"{type(e).__name__}: {e}", time.time() - start


if __name__ == "__main__":
    want = sys.argv[1:]
    tests = [(n[5:], f) for n, f in list(globals().items()) if n.startswith("test_") and (not want or n[5:] in want)]
    failed = 0
    try:
        with ThreadPoolExecutor(min(4, os.cpu_count() or 1)) as pool:
            for name, error, secs in pool.map(run, tests):
                failed += error is not None
                print(f"{'FAIL' if error else 'ok  '} {name} ({secs:.1f} s)" + (f"\n{error}" if error else ""), flush=True)
    finally:
        shutil.rmtree(TMP)
    print(f"boot: {len(tests)} tests, {failed} failed")
    sys.exit(failed != 0)
