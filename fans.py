# Дополнение BatteryHub: скорость кулеров ЦП и ГП.
# Как устроены дополнения: docs/ADDONS.md в репозитории BatteryHub.
import collections
import ctypes
import json
import math
import mmap
import os
import subprocess
import sys
import threading
import time
import traceback
import urllib.request

NAMES = {"cpu": "CPU fan", "gpu": "GPU fan"}
LABELS = {"cpu": "CPU", "gpu": "GPU"}
words = {}                         # перевод: английский текст -> свой язык
KEEP = 15 * 60                     # самый длинный график, секунды
STALL_AFTER = 3                    # столько нулей подряд считаются остановкой
BLINK = 0.8                        # секунд горит и столько же не горит
NO_WINDOW = 0x08000000

settings = {"Seconds": "2", "MaxRpm": "3000", "Colours": "1", "Yellow": "75", "Red": "90",
            "Minutes": "5", "Stall": "1", "Numbers": "1"}
YELLOW, RED = (255, 196, 40), (255, 82, 82)
history = {key: collections.deque() for key in NAMES}      # (время, значение)
latest = {key: (None, "rpm", "") for key in NAMES}          # значение, единица, датчик
lock = threading.Lock()
out_lock = threading.Lock()
memory = {}
picked = {}                        # какой датчик уже выбран: ЦП и ГП
zeros = {}                         # кулер, который крутился: сколько раз подряд он стоит
stopped = []                       # названия остановившихся кулеров ЦП и корпуса


def say(what):
    with out_lock:
        print(json.dumps(what, ensure_ascii=False), flush=True)


def number(key, default):
    try:
        return max(1, int(settings.get(key, default)))
    except ValueError:
        return default


def tr(text):
    return words.get(text, text)


def set_language(code):
    words.clear()
    try:
        with open(f"lang/{os.path.basename(code)}.txt", encoding="utf-8") as f:
            words.update(line.rstrip("\n").split(" = ", 1) for line in f
                         if " = " in line and not line.startswith("#"))
    except OSError:
        pass                       # перевода нет: остаётся английский


# ---------- датчики ----------

def output(args):
    try:
        done = subprocess.run(args, capture_output=True, text=True, errors="replace", timeout=8,
                              stdin=subprocess.DEVNULL, creationflags=NO_WINDOW)
        return done.stdout if done.returncode == 0 else ""
    except (OSError, subprocess.SubprocessError):
        return ""


def walk(node):
    yield node
    for child in node.get("Children", []):
        yield from walk(child)


RETRY = 30                          # секунд не запускать программу после неудачи
later = {}                          # что не получилось -> когда пробовать снова


def seldom(name, ask):
    """PowerShell и nvidia-smi дорогие: после пустого ответа ждём, а не запускаем каждый раз."""
    if time.monotonic() < later.get(name, 0):
        return None
    found = ask()
    if not found:
        later[name] = time.monotonic() + RETRY
    return found


def fans_web():
    """Libre Hardware Monitor, Options > Remote web server > Run."""
    opener = urllib.request.build_opener(urllib.request.ProxyHandler({}))
    try:
        with opener.open("http://127.0.0.1:8085/data.json", timeout=2) as answer:
            tree = json.load(answer)
    except (OSError, ValueError):
        return []
    fans = []
    for node in walk(tree):
        value = str(node.get("Value", ""))
        if value.upper().endswith("RPM"):
            whole = value[:-3].strip().replace(",", ".").replace("\xa0", "").replace(" ", "")
            try:
                fans.append((str(node.get("SensorId", "")), str(node.get("Text", "")), round(float(whole))))
            except ValueError:
                pass
    return fans


def fans_wmi():
    """Старые версии Libre Hardware Monitor и Open Hardware Monitor."""
    script = (
        "foreach ($n in 'root/LibreHardwareMonitor','root/OpenHardwareMonitor') {"
        " Get-CimInstance -Namespace $n -ClassName Sensor -ErrorAction SilentlyContinue |"
        " Where-Object SensorType -eq 'Fan' |"
        " ForEach-Object { '{0}|{1}|{2}' -f $_.Identifier, $_.Name, [int]$_.Value } }"
    )
    fans = []
    for line in output(["powershell", "-NoProfile", "-Command", script]).splitlines():
        parts = line.strip().split("|")
        if len(parts) == 3 and parts[2].isdigit():
            fans.append((parts[0], parts[1], int(parts[2])))
    return fans


def choose(fans):
    """Из всех кулеров выбирает один для ЦП и один для ГП."""
    gpu = [f for f in fans if "gpu" in f[0].lower() or "gpu" in f[1].lower()]
    other = [f for f in fans if f not in gpu]
    named = [f for f in other if "cpu" in f[1].lower()]
    spinning = [f for f in other if f[2] > 0]
    by_id = {f[0]: f for f in other}
    cpu = by_id.get(settings.get("CpuFan")) or by_id.get(picked.get("cpu"))
    if not cpu:
        cpu = (named or spinning or other or [None])[0]
        if cpu and (named or spinning):
            picked["cpu"] = cpu[0]          # иначе при остановке выбрался бы другой кулер
    best_gpu = max(gpu, key=lambda f: f[2]) if gpu else None
    return cpu, best_gpu, other


def watch(others, cpu):
    """Кулеры ЦП и корпуса, которые крутились и встали."""
    stopped.clear()
    for ident, name, rpm in others:
        if rpm > 0:
            zeros[ident] = 0
        elif ident in zeros:                # ноль с самого начала: разъём, скорее всего, пуст
            zeros[ident] += 1
            if zeros[ident] >= STALL_AFTER:
                stopped.append("CPU" if cpu and cpu[0] == ident else name)


def save_choices(others):
    """Список для настройки «датчик кулера ЦП»."""
    text = "".join(f"{ident}\t{name} ({ident.strip('/')})\n" for ident, name, _ in others)
    try:
        with open("choices.txt", encoding="utf-8") as f:
            if f.read() == text:
                return
    except OSError:
        pass
    with open("choices.txt", "w", encoding="utf-8") as f:
        f.write(text)


def nvidia():
    """Видеокарта NVIDIA без Libre Hardware Monitor: только проценты."""
    for line in output(["nvidia-smi", "--query-gpu=fan.speed,name",
                        "--format=csv,noheader,nounits"]).splitlines():
        value, _, name = line.partition(",")
        if value.strip().isdigit():
            return int(value), name.strip()
    return None


def read():
    cpu, gpu, others = choose(fans_web() or seldom("wmi", fans_wmi) or [])
    if others:
        save_choices(others)
    watch(others, cpu)
    found = {"cpu": (None, "rpm", ""), "gpu": (None, "rpm", "")}
    if cpu:
        found["cpu"] = (cpu[2], "rpm", cpu[1])
    if gpu:
        found["gpu"] = (gpu[2], "rpm", gpu[1])
    else:
        percent = seldom("nvidia", nvidia)
        if percent:
            found["gpu"] = (percent[0], "%", percent[1])
    return found


def percent_of_max(value, unit):
    full = 100 if unit == "%" else number("MaxRpm", 3000)
    return min(100, round(100 * value / full))


def level(value, unit):
    """0 обычный, 1 жёлтый, 2 красный."""
    if value is None or settings.get("Colours", "1") == "0":
        return 0
    percent = percent_of_max(value, unit)
    if percent >= number("Red", 90):
        return 2
    return 1 if percent >= number("Yellow", 75) else 0


def alarm(key):
    return key == "cpu" and bool(stopped) and settings.get("Stall", "1") != "0"


def blink_on():
    return int(time.time() / BLINK) % 2 == 0


def reading(key, value, unit):
    # Пустая подпись: BatteryHub берёт наш значок. "!" он вырезает в углу значка сам.
    warn = alarm(key) and blink_on()
    numbers = settings.get("Numbers", "1") != "0"
    said = {"widget": key, "label": "!" if warn else "",
            "room": ["8888 " + tr("rpm") if numbers else " "]}
    if value is None:
        return said | {"text": "—" if numbers else " ", "fill": 0, "hot": warn}
    hot = warn if alarm(key) else level(value, unit) == 2
    text = f"{value} {tr(unit)}" if numbers else " "
    return said | {"text": text, "fill": percent_of_max(value, unit), "hot": hot}


def publish():
    with lock:
        found = dict(latest)
    say({"readings": [reading(k, v[0], v[1]) for k, v in found.items()]})


def blink():
    """Пока кулер стоит, переключает значок."""
    was = None
    while True:
        now = alarm("cpu") and blink_on()
        if now != was:
            was = now
            publish()
        time.sleep(0.1)


def poll():
    while True:
        try:
            found = read()
            now = time.time()
            with lock:
                for key, (value, unit, sensor) in found.items():
                    if sensor and latest[key][2] and sensor != latest[key][2]:
                        history[key].clear()        # выбран другой кулер: старый график не его
                    latest[key] = (value, unit, sensor)
                    if value is not None:
                        history[key].append((now, value))
                    while history[key] and history[key][0][0] < now - KEEP:
                        history[key].popleft()
            publish()
            say({"redraw": True})
        except Exception:
            traceback.print_exc()          # попадёт в журнал дополнения
        time.sleep(number("Seconds", 2))


# ---------- рисование текста (Windows) ----------

class BitmapHeader(ctypes.Structure):
    _fields_ = [("size", ctypes.c_uint32), ("width", ctypes.c_int32), ("height", ctypes.c_int32),
                ("planes", ctypes.c_uint16), ("bits", ctypes.c_uint16), ("compression", ctypes.c_uint32),
                ("image", ctypes.c_uint32), ("xppm", ctypes.c_int32), ("yppm", ctypes.c_int32),
                ("used", ctypes.c_uint32), ("important", ctypes.c_uint32), ("colours", ctypes.c_uint32 * 3)]


gdi = None


def load_gdi():
    """Каждой функции сказано, какие у неё аргументы: иначе Python может упасть на больших номерах."""
    global gdi
    if gdi:
        return
    lib = ctypes.WinDLL("gdi32")
    h, i, u, s = ctypes.c_void_p, ctypes.c_int, ctypes.c_uint32, ctypes.c_wchar_p
    for name, result, args in (
        ("CreateCompatibleDC", h, [h]),
        ("CreateDIBSection", h, [h, h, u, ctypes.POINTER(h), h, u]),
        ("CreateFontW", h, [i, i, i, i, i, u, u, u, u, u, u, u, u, s]),
        ("SelectObject", h, [h, h]),
        ("DeleteObject", i, [h]),
        ("DeleteDC", i, [h]),
        ("SetBkMode", i, [h, i]),
        ("SetTextColor", u, [h, u]),
        ("GetTextExtentPoint32W", i, [h, s, i, ctypes.POINTER(i * 2)]),
        ("TextOutW", i, [h, i, i, s, i]),
        ("GdiFlush", i, []),
    ):
        function = getattr(lib, name)
        function.restype, function.argtypes = result, args
    gdi = lib


def text_mask(text, px, weight):
    """Возвращает ширину, высоту и прозрачность каждой точки надписи."""
    load_gdi()
    dc = gdi.CreateCompatibleDC(None)
    font = gdi.CreateFontW(-px, 0, 0, 0, weight, 0, 0, 0, 1, 0, 0, 4, 0, "Segoe UI")
    old_font = gdi.SelectObject(dc, font)
    size = (ctypes.c_int * 2)()
    gdi.GetTextExtentPoint32W(dc, text, len(text), ctypes.byref(size))
    w, h = max(1, size[0] + 2), max(1, size[1])
    header = BitmapHeader(size=40, width=w, height=-h, planes=1, bits=32)
    bits = ctypes.c_void_p()
    bitmap = gdi.CreateDIBSection(dc, ctypes.byref(header), 0, ctypes.byref(bits), None, 0)
    old_bitmap = gdi.SelectObject(dc, bitmap)
    gdi.SetBkMode(dc, 1)
    gdi.SetTextColor(dc, 0xFFFFFF)
    gdi.TextOutW(dc, 0, 0, text, len(text))
    gdi.GdiFlush()
    alpha = ctypes.string_at(bits, w * h * 4)[1::4]
    gdi.SelectObject(dc, old_bitmap)
    gdi.SelectObject(dc, old_font)
    gdi.DeleteObject(bitmap)
    gdi.DeleteObject(font)
    gdi.DeleteDC(dc)
    return w, h, alpha


# ---------- карточка и значок ----------

class Canvas:
    """Прозрачная картинка: синий, зелёный, красный, прозрачность."""

    def __init__(self, w, h):
        self.w, self.h = w, h
        self.px = bytearray(w * h * 4)

    def dot(self, x, y, colour, alpha):
        if 0 <= x < self.w and 0 <= y < self.h and alpha > 0:
            i = (y * self.w + x) * 4
            r, g, b = colour
            keep = 255 - alpha
            for n, part in enumerate((b * alpha, g * alpha, r * alpha, 255 * alpha)):
                self.px[i + n] = min(255, (part + self.px[i + n] * keep) // 255)

    def text(self, text, x, y, px, colour, weight=400, right=False):
        w, h, alpha = text_mask(text, px, weight)
        if right:
            x -= w
        for row in range(h):
            for column in range(w):
                self.dot(x + column, y + row, colour, alpha[row * w + column])

    def circle(self, cx, cy, radius, colour):
        for y in range(int(cy - radius) - 1, int(cy + radius) + 2):
            for x in range(int(cx - radius) - 1, int(cx + radius) + 2):
                cover = radius + 0.5 - math.hypot(x + 0.5 - cx, y + 0.5 - cy)
                self.dot(x, y, colour, int(255 * min(1, max(0, cover))))

    def line(self, x0, y0, x1, y1, colour, width):
        dx, dy = x1 - x0, y1 - y0
        length = dx * dx + dy * dy or 1
        for y in range(int(min(y0, y1) - width), int(max(y0, y1) + width) + 1):
            for x in range(int(min(x0, x1) - width), int(max(x0, x1) + width) + 1):
                t = max(0, min(1, ((x + 0.5 - x0) * dx + (y + 0.5 - y0) * dy) / length))
                far = math.hypot(x + 0.5 - x0 - t * dx, y + 0.5 - y0 - t * dy)
                cover = int(255 * min(1, max(0, width / 2 + 0.5 - far)))
                i = (y * self.w + x) * 4
                # соседние отрезки не должны делать стык темнее или ярче
                if 0 <= x < self.w and 0 <= y < self.h and cover > self.px[i + 3]:
                    self.px[i:i + 4] = bytes((colour[2] * cover // 255, colour[1] * cover // 255,
                                              colour[0] * cover // 255, cover))


def over(below, above):
    for i in range(0, len(above.px), 4):
        alpha = above.px[i + 3]
        if alpha:
            for n in range(4):
                below.px[i + n] = min(255, above.px[i + n] + below.px[i + n] * (255 - alpha) // 255)


def theme(colours):
    """Цвета темы приходят как 0xBBGGRR: панель, текст, бледный, линии, акцент, ..."""
    found = []
    for part in colours.split(","):
        try:
            v = int(part, 0)
        except ValueError:
            try:
                v = int(part, 16)
            except ValueError:
                continue
        found.append((v & 255, v >> 8 & 255, v >> 16 & 255))
    if len(found) < 5:
        found = [(28, 28, 28), (240, 240, 240), (154, 154, 154), (58, 58, 58), (240, 240, 240)]
    return found[1:5]


def card(key, scale, colours, title):
    text, dim, stroke, accent = theme(colours)

    def px(v):
        return round(v * scale)

    with lock:
        value, unit, sensor = latest[key]
        minutes = number("Minutes", 5)
        since = time.time() - minutes * 60
        past = [(t, v) for t, v in history[key] if t >= since]
    w, h, pad = px(316), px(184), px(14)
    picture = Canvas(w, h)

    def show(v):
        return "—" if v is None else f"{v} {tr(unit)}"

    values = [v for _, v in past]
    mark = icon(px(18), key)                       # значок слева от названия
    for y in range(mark.h):
        for x in range(mark.w):
            picture.dot(pad + x, px(10) + y, text, mark.px[(y * mark.w + x) * 4 + 3])
    picture.text(title or tr(NAMES[key]), pad + px(24), px(10), px(13), text, 600)
    warning = level(value, unit)
    if warning:                                    # цвет предупреждения для числа и графика
        accent = YELLOW if warning == 1 else RED
    picture.text(show(value), pad, px(30), px(32), accent if warning else text, 600)
    average = round(sum(values) / len(values)) if values else None
    picture.text(f"{tr('Average')} {show(average)}", w - pad, px(36), px(12), text, right=True)
    picture.text(f"{tr('max')} {show(max(values, default=None))}", w - pad, px(54), px(11), dim, right=True)

    top, bottom, left, right = px(90), px(148), pad, w - pad - px(54)
    step = 10 if unit == "%" else 100
    low = max(0, (min(values, default=0) // step - 1) * step)
    high = (max(values, default=step) // step + 2) * step
    for y, dashed in ((top, False), ((top + bottom) // 2, True), (bottom, False)):
        for x in range(left, right):
            if not dashed or (x - left) % px(5) < px(2):
                picture.dot(x, y, stroke, 200)
    picture.text(show(high), w - pad, top - px(8), px(11), dim, right=True)
    picture.text(show(low), w - pad, bottom - px(8), px(11), dim, right=True)

    if alarm(key):
        accent = RED
    if past:
        newest = past[-1][0]
        points = [(right - (right - left) * (newest - t) / (minutes * 60),
                   bottom - (bottom - top) * (v - low) / (high - low)) for t, v in past]
        curve = Canvas(w, h)
        for (x0, y0), (x1, y1) in zip(points, points[1:]):
            for x in range(int(x0), int(x1)):          # лёгкая заливка под линией
                start = y0 + (y1 - y0) * (x - x0) / (x1 - x0)
                for y in range(int(start), bottom):
                    picture.dot(x, y, accent, int(50 * (bottom - y) / (bottom - top)))
            curve.line(x0, y0, x1, y1, accent, 2 * scale)
        over(picture, curve)
        picture.circle(points[-1][0], points[-1][1], 2.7 * scale, accent)
    else:
        picture.text(tr("No data. Start LHM"), left, px(108), px(11), dim)

    if alarm(key):
        names = ", ".join(tr(n) for n in stopped)
        picture.text(f"{tr('Stopped')}: {names}"[:42], pad, px(72), px(11), RED, 600)
    elif sensor:
        picture.text(sensor[:40], pad, px(72), px(11), dim)
    picture.text(tr("Last 1 minute" if minutes == 1 else f"Last {minutes} minutes"), left, px(158), px(11), dim)
    picture.text(tr("Now"), right, px(158), px(11), text, right=True)
    return picture


def chip_at(x, y):
    """Значок процессора: квадрат с ножками. Координаты от -1 до 1."""
    ax, ay = abs(x), abs(y)
    far, near = max(ax, ay), min(ax, ay)
    body = 0.26 < far < 0.68
    legs = 0.68 <= far < 1 and (near < 0.11 or 0.3 < near < 0.52)
    return body or legs


def card_at(x, y):
    """Значок видеокарты: плата с двумя кулерами, планка слева и контакты снизу."""
    fans = min(math.hypot(x + 0.3, y + 0.08), math.hypot(x - 0.46, y + 0.08))
    board = -0.72 < x < 1 and -0.6 < y < 0.44 and fans > 0.27
    bracket = -1 < x < -0.76 and -0.82 < y < 0.82
    pins = -0.5 < x < 0.4 and 0.44 <= y < 0.7
    return board or bracket or pins


def fan_at(x, y):
    """Значок вентилятора: втулка и четыре изогнутые лопасти."""
    r = math.hypot(x, y)
    if r < 0.24:
        return True
    turn = (math.atan2(y, x) / math.tau * 4 - r * 0.7) % 1
    return 0.36 < r < 1 and turn < 0.58


def icon(size, key):
    """Чип для ЦП, видеокарта для ГП, в углу вентилятор. Важна только прозрачность."""
    picture = Canvas(size, size)
    shape = chip_at if key == "cpu" else card_at
    for y in range(size):
        for x in range(size):
            inside = 0
            for sx in range(4):
                for sy in range(4):
                    dx = (x + (sx + 0.5) / 4) / size * 2 - 1
                    dy = (y + (sy + 0.5) / 4) / size * 2 - 1
                    fx, fy = (dx - 0.46) / 0.54, (dy - 0.46) / 0.54
                    if math.hypot(fx, fy) < 1.2:      # вентилятор и просвет вокруг него
                        inside += fan_at(fx, fy)
                    else:                             # основной значок сдвинут в другой угол
                        inside += shape((dx + 0.14) / 0.86, (dy + 0.14) / 0.86)
            picture.dot(x, y, (255, 255, 255), inside * 255 // 16)
    return picture


def draw(rest):
    parts = rest.split(" ", 8)
    key = parts[0]
    try:
        _, view, h, scale, _, _, name, colours, title = parts
        if view == "2":
            picture = card(key, float(scale), colours, title)
        elif view == "3":
            picture = icon(max(8, int(h)), key)
        else:
            return say({"drawn": key})
        if name not in memory:
            memory[name] = mmap.mmap(-1, 4 << 20, tagname=name)
        memory[name][:len(picture.px)] = bytes(picture.px)
        say({"drawn": key, "w": picture.w, "h": picture.h, "next": 0, "look": 1,
             "areas": [], "backed": False})
    except Exception:
        traceback.print_exc()
        say({"drawn": key})


def main():
    sys.stdin.reconfigure(encoding="utf-8", errors="replace")
    sys.stdout.reconfigure(encoding="utf-8")
    if os.path.exists("settings.ini"):
        with open("settings.ini", encoding="utf-8", errors="replace") as f:
            settings.update(line.rstrip("\n").split("=", 1) for line in f if "=" in line)
    threading.Thread(target=poll, daemon=True).start()
    threading.Thread(target=blink, daemon=True).start()
    for line in sys.stdin:
        word, _, rest = line.rstrip("\n").partition(" ")
        if word == "set":
            key, _, value = rest.partition(" ")
            if value:
                settings[key] = value
            else:
                settings.pop(key, None)
            with open("settings.ini", "w", encoding="utf-8") as f:
                f.writelines(f"{k}={v}\n" for k, v in settings.items())
            publish()              # настройка видна сразу
        elif word == "lang":
            set_language(rest.strip())
        elif word == "draw":
            draw(rest)
    os._exit(0)                    # BatteryHub закрылся


if __name__ == "__main__":
    main()
