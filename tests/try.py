"""Opens the program like a user would, and checks that its parts work together.

    python3 tests/try.py PROGRAM SCREENSHOT

PROGRAM is the program, or the app on a Mac. This needs a desktop, so it's not part of
`cargo test`. Don't run it while Jellybeacon is open.
"""

import getpass, http.server, json, os, pathlib, socket, subprocess, sys, tempfile, threading, time

program, picture = (str(pathlib.Path(arg).resolve()) for arg in sys.argv[1:])
windows, mac = sys.platform == "win32", sys.platform == "darwin"
binary = f"{program}/Contents/MacOS/jellybeacon" if mac else program


class Jellyfin(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        path = self.path.split("?")[0]
        answer = {"/Users": [{"Name": "demo", "Id": "u1"}], "/Sessions": []}.get(path)
        body = json.dumps(answer).encode()
        self.send_response(404 if answer is None else 200)
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def log_message(self, *_):
        pass


server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Jellyfin)
threading.Thread(target=server.serve_forever, daemon=True).start()
folder = pathlib.Path(tempfile.mkdtemp())
ini = folder / "jellybeacon.ini"
ini.write_text(
    f"[DEFAULT]\njellyfin_host = http://127.0.0.1:{server.server_port}\n"
    "jellyfin_api_key = 0123456789abcdef\njellyfin_username = demo\n"
)


def start():
    options = ["-i", str(ini), "-l", str(folder / "log.txt")]
    if mac:
        subprocess.run(["open", program, "--args", *options], check=True)
    else:
        subprocess.Popen([program, *options])


def processes():
    """The command lines of the program's processes."""
    if windows:
        query = "Get-CimInstance Win32_Process -Filter \"Name = 'jellybeacon.exe'\" | % CommandLine"
        command = ["powershell", "-NoProfile", "-Command", query]
    else:
        command = ["ps", "-axww", "-o", "command="]
    lines = subprocess.run(command, capture_output=True, text=True).stdout.splitlines()
    name = "jellybeacon.exe" if windows else binary
    return [line for line in lines if name in line and "try.py" not in line]


def expect(what, background, window):
    end = time.monotonic() + 120
    while time.monotonic() < end:
        found = processes()
        windows_open = sum("--settings" in line for line in found)
        if (len(found) - windows_open, windows_open) == (background, window):
            print("ok:", what, flush=True)
            return
        time.sleep(0.5)
    log = folder / "log.txt"
    print(log.read_text() if log.exists() else "no log")
    sys.exit(f"FAILED: {what}\n" + "\n".join(found))


def tell(command):
    """What the window would say."""
    data = f"{command}\n".encode()
    if windows:
        with open(rf"\\.\pipe\jellybeacon-{getpass.getuser()}", "r+b", buffering=0) as pipe:
            pipe.write(data)
            time.sleep(1)
        return
    home = pathlib.Path.home() / "Library/Application Support/jellybeacon"
    place = home if mac else pathlib.Path(os.environ["XDG_RUNTIME_DIR"])
    with socket.socket(socket.AF_UNIX) as connection:
        connection.connect(str(place / "jellybeacon.sock"))
        connection.sendall(data)


def use_tray(quits):
    """Click the icon to open the window, or choose the last entry of its menu."""
    if windows:
        import ctypes

        user32 = ctypes.windll.user32
        icon = user32.FindWindowW("tray_icon_app", None)
        assert icon, "there is no tray icon"
        # What the taskbar sends for a click.
        user32.PostMessageW(icon, 6002, 0, 0x0204 if quits else 0x0201)
        user32.PostMessageW(icon, 6002, 0, 0x0205 if quits else 0x0202)
        if quits:
            time.sleep(2)
            take_picture(picture.replace(".png", "-menu.png"))
            for key in 0x26, 0x0D:  # up, enter
                user32.PostMessageW(icon, 0x0100, key, 0)
                time.sleep(0.5)
    elif mac:
        entry = "Quit Jellybeacon" if quits else "Show window"
        script = f"""
            tell application "System Events" to tell (first process whose name is "Jellybeacon" and background only is true or name is "jellybeacon" and background only is true)
                ignoring application responses
                    click menu bar item 1 of menu bar 1
                end ignoring
            end tell
            delay 2
            do shell script "screencapture -x " & quoted form of "{picture.replace(".png", "-menu.png")}"
            do shell script "killall 'System Events'"
            tell application "System Events" to tell (first process whose name is "Jellybeacon" and background only is true or name is "jellybeacon" and background only is true)
                click menu item "{entry}" of menu 1 of menu bar item 1 of menu bar 1
            end tell
        """
        subprocess.run(["osascript", "-e", script], check=True, timeout=60)


def take_picture(picture):
    if windows:
        script = (
            "Add-Type -AssemblyName System.Windows.Forms, System.Drawing;"
            "$s = [Windows.Forms.Screen]::PrimaryScreen.Bounds;"
            "$b = New-Object Drawing.Bitmap $s.Width, $s.Height;"
            "[Drawing.Graphics]::FromImage($b).CopyFromScreen(0, 0, 0, 0, $b.Size);"
            f"$b.Save('{picture}')"
        )
        subprocess.run(["powershell", "-NoProfile", "-Command", script], check=True)
    elif mac:
        subprocess.run(["screencapture", "-x", picture], check=True)


start()
expect("it starts in the background", 1, 0)
time.sleep(4)
start()
expect("opening it again shows the window", 1, 1)
time.sleep(6)
expect("the window stays open", 1, 1)
take_picture(picture)
tell("quit")
expect("everything quits", 0, 0)
assert "Cannot reach Discord" in (folder / "log.txt").read_text(encoding="utf-8")
print("ok: it wrote its log")

if (windows or mac) and "NO_TASKBAR" not in os.environ:
    start()
    expect("it starts again", 1, 0)
    time.sleep(4)
    use_tray(quits=False)
    expect("the tray icon opens the window", 1, 1)
    time.sleep(4)
    use_tray(quits=True)
    expect("the tray icon quits it", 0, 0)
