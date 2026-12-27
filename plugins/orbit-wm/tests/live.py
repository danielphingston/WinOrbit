"""The whole of orbit-wm on a real desktop: key press -> hook -> command -> layout -> windows on the screen.

  python -X utf8 plugins/orbit-wm/tests/live.py              everything, about four minutes
  python -X utf8 plugins/orbit-wm/tests/live.py keys zoom    only these parts

It opens windows of its own on workspace 8 and presses real keys, so hands off meanwhile. The orbit-wm that runs is ended
first and started again at the end. The one under test (target/release, or --exe) has a folder of its own for its files.
What needs no desktop is in pipeline.rs next to this."""
import ctypes as C, os, subprocess as sp, sys, tempfile, time
from ctypes import wintypes as W

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), '..', '..', '..'))
EXE = os.path.join(ROOT, 'target', 'release', 'orbit-wm.exe')
u, k32, dwm, P = C.WinDLL('user32', use_last_error=True), C.windll.kernel32, C.windll.dwmapi, C.c_void_p
u.SetProcessDpiAwarenessContext(P(-4))
for f in (u.FindWindowW, u.GetPropW, u.GetForegroundWindow, u.SendMessageW, k32.OpenProcess):
    f.restype = P
EACH = C.WINFUNCTYPE(C.c_int, P, P)

# ---------- windows

forms, home = [], tempfile.mkdtemp(prefix='orbit-wm-test-')
LOG = os.path.join(home, 'WinOrbit', 'wm.log')


def top(kind):
    """The visible windows of a class, front to back."""
    out = []

    def each(h, _):
        name = C.create_unicode_buffer(99)
        u.GetClassNameW(P(h), name, 99)
        if name.value == kind and u.IsWindowVisible(P(h)):
            out.append(h)
        return 1
    u.EnumWindows(EACH(each), 0)
    return out


def find(n): return u.FindWindowW(None, 'live ' + n)
def manager(): return u.FindWindowW('OrbitWm', None)


def frame(h):
    r = W.RECT()
    dwm.DwmGetWindowAttribute(P(h), 9, C.byref(r), 16)
    return r.left, r.top, r.right, r.bottom


def cloaked(h):
    c = C.c_uint()
    dwm.DwmGetWindowAttribute(P(h), 14, C.byref(c), 4)
    return c.value != 0


def R(n): return frame(find(n))
def X(n): return R(n)[0]
def Y(n): return R(n)[1]
def wide(n): return R(n)[2] - R(n)[0]
def high(n): return R(n)[3] - R(n)[1]
def on(n): return bool(find(n)) and not cloaked(find(n))
def vis(): return ''.join(n for n in 'ABCDE' if on(n))
def space(n): return u.GetPropW(P(find(n)), 'OrbitWmSpace')
def front(): return next((n for n in 'ABCDE' if find(n) and find(n) == u.GetForegroundWindow()), None)
def strips(): return top('OrbitWmTabs')
def icons(): return [frame(h) for h in top('OrbitWmIcons')]
def stage(): return bool(top('OrbitWmFlight'))


def soon(cond, t=3.0):
    """Waits for it, as programs take their time."""
    end = time.time() + t
    while time.time() < end:
        if cond():
            return True
        time.sleep(.03)
    return bool(cond())


COLOURS = dict(A='DarkSlateBlue', B='SeaGreen', C='Sienna', D='Teal', E='Olive')


def form(n, extra=''):
    ps = (f"Add-Type -A System.Windows.Forms; $f=New-Object Windows.Forms.Form; $f.Text='live {n}'; "
          f"$f.BackColor='{COLOURS[n]}'; {extra}; [void]$f.ShowDialog()")
    forms.append(sp.Popen(['powershell', '-NoProfile', '-WindowStyle', 'Hidden', '-Command', ps]))
    soon(lambda: find(n), 10)
    time.sleep(.7)


def later(ms, js): return f"$t=New-Object Windows.Forms.Timer; $t.Interval={ms}; $t.Add_Tick({{$t.Stop(); {js}}}); $t.Start()"


def close(*names):
    for n in names:
        u.PostMessageW(P(find(n)), 0x10, 0, 0)
    time.sleep(.8)


# ---------- keys and mouse

KEYS = dict(Win=0x5B, Shift=0x10, Ctrl=0x11, Alt=0x12, Left=0x25, Up=0x26, Right=0x27, Down=0x28, Enter=0x0D, Esc=0x1B, Space=0x20, F5=0x74)
KEYS.update({'\\': 0xDC, "'": 0xDE})
EXTENDED = {0x25, 0x26, 0x27, 0x28, 0x5B}


def vk(n): return KEYS.get(n) or ord(n)
def key(x, up=False): u.keybd_event(x, u.MapVirtualKeyW(x, 0), (2 if up else 0) | (1 if x in EXTENDED else 0), 0)


def press(combo, hold=.015):
    keys = [vk(n) for n in combo.split('+')]
    try:
        for x in keys:
            key(x)
            time.sleep(hold)
    finally:
        for x in reversed(keys):
            key(x, True)
            time.sleep(hold * .7)


def k(*combos, t=.4):
    for c in combos:
        press(c)
        time.sleep(t)


def at(x, y): u.SetCursorPos(int(x), int(y))
def mouse(what, by=0): u.mouse_event(what, 0, 0, by, 0)


def wheel(by, x, y):
    at(x, y)
    key(vk('Win'))
    time.sleep(.05)
    mouse(0x800, by)
    time.sleep(.05)
    key(vk('Win'), True)
    time.sleep(.45)


# ---------- the program

def config(rows):
    """The default one; `rows`: tiles stand in a row as in i3, which is easier to count on."""
    text = open(os.path.join(ROOT, 'plugins', 'orbit-wm', 'orbitwm.conf'), encoding='utf8').read()
    assert 'auto_split yes' in text
    os.makedirs(os.path.join(home, 'WinOrbit'), exist_ok=True)
    with open(os.path.join(home, 'WinOrbit', 'orbitwm.conf'), 'w', encoding='utf8') as f:
        f.write(text.replace('auto_split yes', 'auto_split no') if rows else text)


def start(wait=True):
    p = sp.Popen([EXE], env={**os.environ, 'APPDATA': home})
    if wait:
        soon(manager, 5)
        time.sleep(1)
    return p


def tell(*words): return sp.run([EXE, *words], capture_output=True, text=True, env={**os.environ, 'APPDATA': home})
def msg(line): return tell('--msg', line)


failed, count = [], 0


def ok(what, cond, info=''):
    global count
    count += 1
    if not cond:
        failed.append(what)
        print('  FAIL', what, info, '| front', front(), {n: (on(n), R(n)) for n in 'ABCDE' if find(n)})


# ---------- what is tested

def keys():
    """Every kind of shortcut."""
    for n in 'ABC':
        form(n)
    ok('three side by side', X('A') < X('B') < X('C') and front() == 'C')
    k('Win+Left')
    ok('focus left', front() == 'B')
    k('Win+Right')
    ok('focus right', front() == 'C')
    k('Win+Left', 'Win+Shift+Right')
    ok('move right', X('B') > X('C'))
    k('Win+Shift+Left')
    ok('move left', X('B') < X('C'))
    k('Win+Right', 'Win+B')
    form('D')
    ok('Win+B opens below', X('D') == X('C') and Y('D') > Y('C'))
    k('Win+Up')
    ok('focus up', front() == 'C')
    k('Win+Down')
    ok('focus down', front() == 'D')
    k('Win+T')
    ok('turned', Y('D') == Y('C') and X('D') > X('C'))
    k('Win+T')
    k('Win+W')
    ok('tabs', on('D') and not on('C') and len(strips()) == 1)
    k('Win+Left')
    ok('arrows between tabs', front() == 'C' and on('C') and not on('D'))
    k('Win+Shift+W')
    ok('stacked', on('C') and not on('D') and len(strips()) == 1)
    k('Win+Down', 'Win+T')
    ok('tabs end', on('C') and on('D') and not strips())
    if Y('C') == Y('D'):
        k('Win+T')
    k('Win+F')
    ok('full screen', wide('D') >= u.GetSystemMetrics(0) - 2, R('D'))
    k('Win+F', 'Win+Shift+Space')
    x = X('D')
    k('Win+Shift+Left')
    ok('a floating window moves', X('D') < x, (x, X('D')))
    k('Win+Ctrl+Space')
    ok('focus to the tiles', front() in ('A', 'B', 'C'))
    k('Win+Ctrl+Space', 'Win+Shift+Space', 'Win+Shift+\\')
    ok('scratchpad hides', not on('D'))
    k('Win+\\')
    ok('scratchpad shows', on('D') and front() == 'D')
    k('Win+Shift+Space', 'Win+Shift+M', 'A', 'Win+Left', "Win+'", 'A')
    ok('to the mark', front() == 'D')
    while front() != 'A' and X(front() or 'A') > X('A'):
        k('Win+Left')
    w = wide('A')
    k('Win+Z', 'Right')
    a = wide('A')
    k('Left', 'Left')
    b = wide('A')
    k('Esc')
    ok('resize mode', a > w > b, (w, a, b))
    k('Win+7')
    ok('another workspace hides them', vis() == '')
    k('Win+8')
    ok('and back', vis() == 'ABCD')
    k('Win+Shift+7', 'Win+7')
    ok('moved to workspace 7', vis() == 'A' and space('A') == 7, vis())
    k('Win+Shift+8', 'Win+8')


def titles():
    """Title bars go and come back, and tiles stay in their places meanwhile."""
    form('A')
    form('B')
    was, titled = [R(n) for n in 'AB'], lambda n: u.GetWindowLongW(P(find(n)), -16) & 0xC00000 == 0xC00000
    near = lambda: all(abs(p - q) <= 4 for a, b in zip(was, (R(n) for n in 'AB')) for p, q in zip(a, b))
    for i in range(3):
        press('Win+Y')
        ok('no title bars', soon(lambda: not titled('A') and not titled('B')))
        ok('the same places without', soon(near, 1), (was, [R(n) for n in 'AB']))
        press('Win+Y')
        ok('title bars are back', soon(lambda: titled('A') and titled('B')))
        ok('the same places with', soon(near, 1), (was, [R(n) for n in 'AB']))
    u.ShowWindowAsync(P(find('B')), 3)
    ok('maximised by the user is left alone', soon(lambda: u.IsZoomed(P(find('B')))) and (time.sleep(.8) or u.IsZoomed(P(find('B')))))
    u.ShowWindowAsync(P(find('B')), 9)
    ok('and tiled again after', soon(near), (was, [R(n) for n in 'AB']))


def sizes():
    """Programs that want another size, hang, or move by themselves."""
    fit = lambda a, b: abs(R(a)[2] + 14 - R(b)[0]) <= 8  # b begins where a ends, plus gap and borders
    form('A')
    form('B', later(1500, '$f.MinimumSize=New-Object Drawing.Size 1700,300'))
    ok('one needs more room later', soon(lambda: wide('B') >= 1680 and fit('A', 'B'), 5), (R('A'), R('B')))
    close('B')
    ok('closed: the other fills up', wide('A') > 2000)
    form('B', later(1500, 'Start-Sleep -Milliseconds 2500'))
    time.sleep(.9)
    form('C')
    even = lambda: abs(wide('A') - wide('B')) < 12 and abs(wide('B') - wide('C')) < 12 and fit('A', 'B') and fit('B', 'C')
    ok('one that hangs for a while', soon(even, 7), [R(n) for n in 'ABC'])
    r = R('B')
    u.SetWindowPos(P(find('B')), None, r[0] + 150, r[1] + 90, 900, 600, 0x14)
    ok('moved by itself: goes back', soon(even, 3), (r, R('B')))
    form('D', later(1000, "$s=$f.Bounds; $f.FormBorderStyle='None'; $f.Bounds=[Windows.Forms.Screen]::PrimaryScreen.Bounds; Start-Sleep 0; "
         "$q=New-Object Windows.Forms.Timer; $q.Interval=2500; $q.Add_Tick({$q.Stop(); $f.FormBorderStyle='Sizable'; $f.Bounds=$s}.GetNewClosure()); $q.Start()"))
    screen = u.GetSystemMetrics(0)
    ok('full screen by itself is left alone', soon(lambda: wide('D') >= screen) and (time.sleep(1) or wide('D') >= screen), R('D'))
    ok('and tiled again after', soon(lambda: wide('D') < screen / 2, 5), R('D'))


def resizing():
    """With the mouse and with keys, also after a program could not get smaller for a while."""
    fit = lambda a, b: abs(R(a)[2] + 14 - R(b)[0]) <= 8

    def drag(by):
        x, y = R('A')[2] + 2, (R('A')[1] + R('A')[3]) // 2  # the edge to take hold of lies just outside of what is seen
        at(x, y)
        time.sleep(.15)
        mouse(2)
        for i in range(1, 11):
            at(x + by * i // 10, y)
            time.sleep(.03)
        mouse(4)

    stiff = '$f.MinimumSize=New-Object Drawing.Size 1700,300; ' + later(4000, '$f.MinimumSize=New-Object Drawing.Size 200,200')
    for how in 'mouse', 'keys':
        form('A', later(2500, stiff.replace('$t', '$q').replace('$q.Stop', '$this.Stop')))
        form('B')
        half = wide('A')
        ok('needs more room for a while', soon(lambda: wide('A') >= 1680 and fit('A', 'B'), 5), (half, R('A'), R('B')))
        time.sleep(4.5)
        was = wide('A')
        if how == 'mouse':
            drag(-700)
        else:
            k('Win+Left')
            msg('resize shrink width 700 px')
        time.sleep(1.2)
        ok(f'{how}: smaller, and stays so', abs(was - 700 - wide('A')) < 40 and fit('A', 'B'), (was, R('A'), R('B')))
        if how == 'mouse':
            drag(300)
            time.sleep(1.2)
            ok('mouse: larger again', abs(was - 400 - wide('A')) < 40 and fit('A', 'B'), (was, R('A'), R('B')))
        close('A', 'B')


def spiral():
    """New windows split the tile with the focus along its longer side."""
    for n in 'ABCDE':
        form(n)
    r = {n: R(n) for n in 'ABCDE'}
    ok('B beside A', X('B') >= r['A'][2] - 1 and high('A') > 1.8 * high('B'), r)
    ok('C below B', Y('C') >= r['B'][3] and X('C') == X('B'), r)
    ok('D beside C', X('D') >= r['C'][2] and Y('D') == Y('C'), r)
    ok('E below D', Y('E') >= r['D'][3] and X('E') == X('D'), r)
    k('Win+Shift+Q', t=1)
    ok('closing gives the room back', high('D') > r['D'][3] - r['D'][1] + 100)


def crowd():
    """Windows without room become icons that one can zoom into."""
    for n in 'ABCDE':
        form(n, '$f.MinimumSize=New-Object Drawing.Size 700,500')
    time.sleep(1)
    ok('a new one in a full corner is seen', front() == 'E' and on('E'), vis())
    out = lambda: k('Win+Ctrl+Down', 'Win+Ctrl+Down', 'Win+Ctrl+Down')
    out()
    t = icons()
    ok('zoomed out: icons', len(t) == 1 and front() is None and 'E' not in vis() and 'A' in vis(), (vis(), t))
    b = [R(n) for n in vis()] + t
    apart = lambda a, c: a[0] >= c[2] - 1 or c[0] >= a[2] - 1 or a[1] >= c[3] - 1 or c[1] >= a[3] - 1
    ok('no overlap', all(apart(a, c) for i, a in enumerate(b) for c in b[:i]), b)
    k('Win+Ctrl+Up')
    ok('keys open them', on('E') and front() is not None, vis())
    out()
    t = icons()[0]
    x, y = (t[0] + t[2]) // 2, (t[1] + t[3]) // 2
    wheel(120, x, y)
    ok('the wheel opens them', on('E') and front() is not None, vis())
    out()
    at(x + 15, y)
    mouse(2)
    mouse(4)
    ok('a click opens them', soon(lambda: front() in ('D', 'E')))
    k('Win+Shift+Q', t=1)
    ok('closed: room again', len(vis()) == 4 and not icons(), (vis(), icons()))


def zoom():
    """The way into a group and back: seen each time, soon, and over in time."""
    for n in 'ABCDE':
        form(n, '$f.MinimumSize=New-Object Drawing.Size 700,500')
    time.sleep(1)
    out = lambda: k('Win+Ctrl+Down', 'Win+Ctrl+Down', 'Win+Ctrl+Down', t=.6)
    out()
    base = vis()

    def flight(go):
        t0, a, b = time.perf_counter(), None, None
        go()
        while time.perf_counter() - t0 < 1:
            s, now = stage(), (time.perf_counter() - t0) * 1000
            if s and a is None:
                a = round(now)
            if not s and a is not None:
                b = round(now)
                break
            time.sleep(.001)
        time.sleep(.3)
        return a, b
    by_key = [flight(lambda: press('Win+Ctrl+Up' if i % 2 == 0 else 'Win+Ctrl+Down', 0)) for i in range(6)]
    out()
    x, y = [(p + q) // 2 for p, q in zip(icons()[0][:2], icons()[0][2:])]
    at(x, y)
    by_wheel = []
    for d in (120, -120) * 3:
        key(vk('Win'))
        time.sleep(.15)
        by_wheel.append(flight(lambda: mouse(0x800, d)))
        key(vk('Win'), True)
        time.sleep(.3)
    print('  zoom from/to ms: keys', by_key, 'wheel', by_wheel)
    ok('flies each time', all(a and b and 120 < b - a < 420 for a, b in by_key + by_wheel))
    ok('starts at once', all(a and a < 130 for a, _ in by_key + by_wheel) and sorted(a or 999 for a, _ in by_wheel)[3] <= SNAPPY, SNAPPY)
    out()
    for _ in range(6):
        for c in ['Win+Ctrl+Up'] * 4 + ['Win+Ctrl+Down'] * 5:
            press(c, 0)
            time.sleep(.03)
    time.sleep(1.6)
    f = u.GetForegroundWindow()
    ok('fast zooming ends where it should', vis() == base and not stage(), (base, vis()))
    ok('no hidden window has the focus', not f or not cloaked(f))
    ok('none between workspaces', flight(lambda: press('Win+9', 0)) == (None, None))
    k('Win+8')


SNAPPY = 60  # ms, the middle one of the wheel: 35 to 41 on a quiet PC, 50 on a busy one. 23 of them are the picture of the screen


def start_menu():
    """Letting go of Win after a shortcut must open nothing, however fast it was."""
    form('A')
    form('B')

    def shell():
        name = C.create_unicode_buffer(99)
        u.GetClassNameW(P(u.GetForegroundWindow() or 0), name, 99)
        return 'CoreWindow' in name.value or bool(top('WinOrbitMap'))
    for hold in (.02, .004, 0):
        opened = 0
        for c in ['Win+Left', 'Win+Right'] * 6:
            press(c, hold)
            time.sleep(.35)
            if shell():
                opened += 1
                k('Esc')
        ok(f'nothing opens, keys {round(hold * 1000)} ms apart', opened == 0, f'{opened} of 12')
    ok('and they worked', front() in ('A', 'B'))


def outside():
    """What other programs may ask for, and lines that make no sense."""
    form('A')
    form('B')
    ok('a command', msg('focus left').returncode == 0 and soon(lambda: front() == 'A'))
    r = msg('exec notepad.exe')
    ok('starting programs is refused, and says so', r.returncode == 1 and 'exec' in r.stderr and 'not understood' not in r.stderr, r.stderr)
    ok('also behind a condition', msg('[title="live A"] exec notepad.exe').returncode == 1)
    ok('nonsense is refused', msg('dance').returncode == 1)
    ok('a second copy is refused', tell().returncode == 1)

    class Data(C.Structure):
        _fields_ = [('what', C.c_size_t), ('size', W.DWORD), ('data', P)]
    text = C.create_unicode_buffer('focus right')
    whole = C.sizeof(text)
    for what, size, data in ((0x4F574D31, whole - 1, text), (0x4F574D31, 0, text), (0x4F574D31, whole, None), (1, whole, text), (0x4F574D31, 1 << 20, C.create_string_buffer(1 << 20))):
        d = Data(what, size, C.cast(data, P) if data else None)
        ok(f'a message of {size} bytes is refused', not u.SendMessageW(P(manager()), 0x4A, 0, C.byref(d)))
    ok('it is still there', manager() and msg('focus right').returncode == 0 and soon(lambda: front() == 'B'))


def add(*lines):
    """The default config with these lines."""
    config(False)
    with open(os.path.join(home, 'WinOrbit', 'orbitwm.conf'), 'a', encoding='utf8') as f:
        f.write('\n'.join(('', *lines, '')))
    ok('the config is read again', msg('reload').returncode == 0)


def homes():
    """Where programs open: pinned, on the default workspace, or in sight."""
    add('default_workspace 7')
    form('A')
    ok('a new program opens on the default workspace, out of sight', soon(lambda: space('A') and not on('A')), vis())
    form('B')
    ok('its second window opens in sight', on('B'), vis())
    k('Win+7')
    ok('there it is', soon(lambda: vis() == 'A'), vis())
    k('Win+8')
    u.ShowWindow(P(find('B')), 6)
    time.sleep(.6)
    close('A')
    u.ShowWindow(P(find('B')), 9)
    ok('one that was only minimised comes back in sight', soon(lambda: vis() == 'B'), vis())
    add('remember_workspace [exe="^powershell"]')
    k('Win+Shift+6')
    time.sleep(.3)
    close('B')
    form('D')
    ok('a program opens where it was last', soon(lambda: space('D') and not on('D')), vis())
    k('Win+6')
    ok('namely there', soon(lambda: on('D')), vis())
    time.sleep(.6)
    tell('--stop')
    soon(lambda: not manager(), 5)
    global running
    running = start()
    ok('also after a new start', soon(lambda: space('D') and not on('D')), vis())
    k('Win+6')
    ok('namely there, too', soon(lambda: on('D')), vis())
    k('Win+8')
    add('assign [title="^live C$"] 7', 'follow_new_windows yes')
    form('C')
    ok('a pinned one opens on its workspace, which is shown', soon(lambda: vis() == 'C' and front() == 'C'), vis())
    k('Win+8')
    ok('and stays there', soon(lambda: vis() == ''), vis())


def above(a, b):
    """Whether window a lies over window b. None if one of them is not there."""
    seen = []
    u.EnumWindows(EACH(lambda h, _: seen.append(h) or 1), 0)
    return seen.index(a) < seen.index(b) if a in seen and b in seen else None


# told to close, it becomes a window instead
SMALL = "$f.Add_FormClosing({$_.Cancel=$true; $f.FormBorderStyle='Sizable'; $f.Bounds=New-Object Drawing.Rectangle 300,200,900,600})"
GAME = "$f.FormBorderStyle='None'; $f.StartPosition='Manual'; $f.Bounds=[Windows.Forms.Screen]::PrimaryScreen.Bounds; " + SMALL


def play():
    """A window that fills the screen by itself has a workspace to itself."""
    global running
    add('bindsym $mod+Shift+g games show')
    screen = (0, 0, u.GetSystemMetrics(0), u.GetSystemMetrics(1))
    full = lambda: on('C') and R('C') == screen
    form('A')
    form('C', GAME)
    ok('it is shown at once, alone', soon(lambda: vis() == 'C' and front() == 'C') and full(), vis())
    form('B')
    ok('another program opens elsewhere, and the game keeps the focus', soon(lambda: vis() == 'C' and front() == 'C') and full(), vis())
    k('Win+Shift+G')
    ok('away from it: the tiles, without the game', soon(lambda: vis() == 'AB' and front() in ('A', 'B')), vis())
    k('Win+7', 'Win+8')
    ok('no other workspace has it', vis() == 'AB', vis())
    k('Win+Shift+G')
    ok('and back', soon(lambda: vis() == 'C' and front() == 'C') and full(), vis())
    k('Win+8')
    u.ShowWindow(P(find('C')), 5)
    press('Alt+X')  # gives this program the right to do what Alt+Tab does
    u.SetForegroundWindow(P(find('C')))
    ok('going to its window leads there', soon(lambda: vis() == 'C' and front() == 'C') and full(), vis())
    close('C')
    ok('as a window it is a tile among the others', soon(lambda: vis() == 'ABC' and wide('C') < screen[2] * .8), vis())
    form('D', GAME)
    ok('a second one', soon(lambda: vis() == 'D'), vis())
    tell('--stop')
    ok('after the end all are there', soon(lambda: vis() == 'ABCD' and R('D') == screen, 5), vis())
    soon(lambda: not manager(), 5)
    running = start()
    ok('started again: alone, with the focus', soon(lambda: vis() == 'D' and front() == 'D'), vis())
    forms[-1].kill()
    ok('when it is over, the others are back', soon(lambda: vis() == 'ABC'), vis())


def bars():
    """A game that opens as a window and fills the screen a little later is not touched when a bar comes and goes."""
    screen = (0, 0, u.GetSystemMetrics(0), u.GetSystemMetrics(1))
    form('A')
    form('E', later(2500, "$f.FormBorderStyle='None'; $f.Bounds=[Windows.Forms.Screen]::PrimaryScreen.Bounds"))
    ok('first it is a window', R('E') != screen, R('E'))
    ok('then it fills the screen', soon(lambda: R('E') == screen, 6), R('E'))
    ok('and is alone', soon(lambda: vis() == 'E' and front() == 'E'), vis())
    area = W.RECT()
    u.SystemParametersInfoW(0x30, 0, C.byref(area), 0)
    seen = set()
    try:
        for less in (6, 0):
            now = W.RECT(area.left, area.top, area.right, area.bottom - less)
            u.SystemParametersInfoW(0x2F, 0, C.byref(now), 2)
            end = time.time() + 1.5
            while time.time() < end:
                seen.add((R('E'), len(top('OrbitWmBorder'))))
                time.sleep(.01)
    finally:
        u.SystemParametersInfoW(0x2F, 0, C.byref(area), 2)
    ok('it stays as it is, without a border', seen == {(screen, 0)}, seen)


def menu():
    """The menu of a window, with Win and the right mouse button."""
    chosen = os.path.join(home, 'WinOrbit', 'orbitwm-menu.conf')
    shown = lambda: bool(top('#32768'))
    middle = lambda n: ((X(n) + R(n)[2]) // 2, (Y(n) + R(n)[3]) // 2)
    counts = "$f.Add_MouseUp({if ($_.Button -eq 'Right') {$f.Text='live E'}})"

    def click(x, y, win=True):
        at(x, y)
        if win:
            key(vk('Win'))
            time.sleep(.05)
        mouse(8)
        time.sleep(.05)
        if win:
            key(vk('Win'), True)  # before the button, which is the harder case
            time.sleep(.05)
        mouse(16)
        time.sleep(.3)

    def pick(n, letters):
        """Opens it on a window and types the first letters of its entries, as anyone can; Enter for one that is not alone with it."""
        click(*middle(n))
        ok(f'it opens on {n}', soon(shown), letters)
        for x in letters:
            press(x)
            time.sleep(.15)
        time.sleep(.3)
        return soon(lambda: not shown(), 1)

    form('A')
    form('B', counts)
    wide_a = wide('A')
    click(*middle('A'))
    ok('it opens on a window without the focus', soon(shown))
    press('Esc')
    ok('Escape closes it, and nothing has changed', soon(lambda: not shown() and front() == 'B') and wide('A') == wide_a, front())
    ok('the program was told of no click', not find('E'))
    ok('Start stays shut', not u.FindWindowW('Windows.UI.Core.CoreWindow', 'Start') or cloaked(u.FindWindowW('Windows.UI.Core.CoreWindow', 'Start')))
    pick('A', ['F', 'Enter'])
    ok('Floating', soon(lambda: wide('A') < wide_a * .95 or wide('B') > wide_a * 1.5), (R('A'), R('B')))
    msg('[title="^live A$"] floating disable')
    time.sleep(.4)
    # Move to > Workspace 7: down to the submenu, into it, and seven down
    pick('A', ['M'] + ['Down'] * 6 + ['Enter'])
    ok('Move to workspace 7', soon(lambda: space('A') == 7 and vis() == 'B'), (space('A'), vis()))
    pick('B', ['A', 'Enter'])
    ok('Always open on: where it was last', soon(lambda: os.path.isfile(chosen)) and 'remember_workspace [exe="^powershell.exe$"] yes' in open(chosen, encoding='utf8').read())
    pick('B', ['L', 'Enter'])
    ok('Left alone: no longer ours', soon(lambda: not space('B') and not space('A') and vis() == 'AB'), (space('A'), space('B'), vis()))
    pick('B', ['L', 'Enter'])
    ok('and taken back', soon(lambda: space('B') and space('A')), (space('A'), space('B')))
    msg('[title="^live B$"] focus')
    time.sleep(.4)
    pick('B', ['C', 'Enter'])
    ok('Close', soon(lambda: not find('B')))
    click(*middle('A'), win=False)
    ok('a click without Win is none of ours', not space('A') or not shown())
    press('Esc')
    form('B', GAME + '; ' + counts)
    soon(lambda: vis() == 'B')
    time.sleep(.7)
    click(*middle('B'))
    ok('in a game the click is the game\'s', soon(lambda: find('E')) and not shown())


def game():
    """The same with `game_workspace no`: it is hidden with its workspace and otherwise left alone."""
    global running
    add('game_workspace no')
    screen = (0, 0, u.GetSystemMetrics(0), u.GetSystemMetrics(1))
    full = lambda: R('C') == screen
    form('A')
    form('B')
    tiles = R('A'), R('B')
    like = GAME
    form('C', like)
    ok('it is left as it is', full() and front() == 'C' and (R('A'), R('B')) == tiles, (R('C'), tiles))
    dock, seen = top('OrbitWmDock'), set()
    for _ in range(100 if dock else 0):
        seen.add(above(dock[0], find('C')))
        time.sleep(.025)
    ok('the workspaces on the dock stay below it', seen <= {False}, seen)
    k('Win+7')
    ok('another workspace: hidden', soon(lambda: vis() == '') and front() is None, vis())
    k('Win+8')
    ok('back: in front, as it was', soon(lambda: front() == 'C') and full() and vis() == 'ABC', vis())
    k('Win+Left')
    ok('to the tiles: all above it', soon(lambda: front() in ('A', 'B') and above(find('A'), find('C')) and above(find('B'), find('C'))), front())
    k('Win+Ctrl+Space')
    ok('to it again: above the tiles', soon(lambda: front() == 'C' and above(find('C'), find('A'))) and full())
    k('Win+Shift+Left', 'Win+F')
    ok('nothing moves it', full())
    k('Win+Shift+7')
    ok('sent away', soon(lambda: vis() == 'AB'), vis())
    k('Win+7')
    ok('and there it is', soon(lambda: vis() == 'C') and full())
    k('Win+8')
    tell('--stop')
    ok('after the end it is as before', soon(lambda: on('C') and full() and not space('C'), 5), R('C'))
    soon(lambda: not manager(), 5)
    running = start()
    msg('workspace 8')
    time.sleep(.5)
    form('D', like)
    ok('a second one', R('D') == screen and vis() == 'D', vis())
    close('D')
    ok('as a window it is a tile', soon(lambda: wide('D') > 2400 and Y('D') > 0), R('D'))



def desktop():
    """Win+D shows the desktop, and everything comes back to where it was."""
    def small(n): return bool(u.IsIconic(P(find(n))))
    def as_before(was): return soon(lambda: not any(small(n) for n in 'ABC') and {n: R(n) for n in 'ABC'} == was, 4)
    def places(): return {n: R(n) for n in 'ABC'}
    for n in 'ABC':
        form(n)
    k('Win+Left')
    was = places()
    for how in ('Win+D', 'one of them', 'Win+3'):
        k('Win+D')
        ok('the desktop shows', soon(lambda: all(small(n) for n in 'ABC')))
        time.sleep(.8)
        ok('the borders are gone', not top('OrbitWmBorder'))
        ok('they stay on their workspace', {space(n) for n in 'ABC'} == {space('A')} and space('A'))
        if how == 'one of them':
            u.ShowWindow(P(find('B')), 9)
            u.SetForegroundWindow(P(find('B')))
        elif how == 'Win+3':
            k('Win+3', t=1)
            ok('another workspace is empty', soon(lambda: vis() == ''), vis())
            k('Win+8')
        else:
            k('Win+D')
        ok(f'all are back with {how}', as_before(was), (was, places()))
        ok('with borders', soon(lambda: top('OrbitWmBorder')))
    # those of another workspace, which Windows minimises as well: by shortcut, and picked on WinOrbit's map
    k('Win+7')
    form('D')
    form('E')
    there = {n: R(n) for n in 'DE'}
    def both(): return soon(lambda: vis() == 'DE' and not any(small(n) for n in 'DE') and {n: R(n) for n in 'DE'} == there, 4)
    for how in ('Win+7', 'the map'):
        k('Win+8', t=.8)
        k('Win+D', t=1)
        ok('they are minimised too', small('D') and small('E'))
        if how == 'the map':
            u.ShowWindowAsync(P(find('D')), 9)
            key(0xE8); key(0xE8, True)
            u.SetForegroundWindow(P(find('D')))
        else:
            k('Win+7')
        ok(f'the other workspace is whole with {how}', both(), (vis(), there, {n: (small(n), R(n)) for n in 'DE'}))
        ok('and has the focus', soon(lambda: front() in ('D', 'E')), front())
        ok('with its borders', soon(lambda: top('OrbitWmBorder')))
        k('Win+8', t=1)
        ok(f'and so is the first, after {how}', vis() == 'ABC' and as_before(was), (vis(), was, places()))
    close('D', 'E')
    k('Win+D')
    soon(lambda: all(small(n) for n in 'ABC'))
    form('D')
    ok('a new one joins them', soon(lambda: vis() == 'ABCD' and not any(small(n) for n in 'ABCD'), 4), vis())
    close('D')
    ok('and they fill its place', as_before(was), (was, places()))
    u.ShowWindow(P(find('B')), 6)
    ok('one minimised by itself makes room', soon(lambda: high('C') > was['C'][3] - was['C'][1] + 50 or wide('C') > was['C'][2] - was['C'][0] + 50), (was, places()))


def tray():
    """A program that was closed to the tray stays there, however often tiling starts and ends."""
    global running
    form('A', '[Windows.Forms.Application]::Run($f)')
    form('B')
    a = find('A')
    u.ShowWindow(P(a), 0)
    ok('the other one fills its place', soon(lambda: wide('B') > u.GetSystemMetrics(0) * .9), R('B'))
    seen = lambda: bool(u.IsWindowVisible(P(a)))
    k('Win+7', 'Win+8')
    ok('not opened by a change of workspace', not seen())
    tell('--stop')
    soon(lambda: not manager(), 5)
    ok('not opened when tiling ends', not soon(seen, 1.5))
    running = start()
    ok('nor when it starts', not soon(seen, 1.5))
    running.kill()
    ok('nor when it is killed', not soon(seen, 2))
    running = start()
    msg('workspace 8')
    u.ShowWindow(P(a), 5)
    ok('it is tiled once it is opened', soon(lambda: on('A') and space('A')), R('A'))


def ends():
    """However it ends, all windows are back where they were."""
    global running
    form('A', "$f.StartPosition='Manual'; $f.Bounds=New-Object Drawing.Rectangle 300,200,900,600")
    form('B')

    def back(what):
        ok(f'{what}: all are seen', soon(lambda: on('A') and on('B'), 5))
        ok(f'{what}: no marks stay', soon(lambda: not space('A') and not space('B')))
    k('Win+7')
    ok('hidden before', vis() == '')
    t = time.time()
    u.PostMessageW(P(manager()), 0x10, 0, 0)
    soon(lambda: not manager(), 3)
    second = start(wait=False)  # at once, as when tiling is turned off and on
    code = None
    try:
        code = running.wait(4)
    except sp.TimeoutExpired:
        pass
    ok('it ends without an error', code == 0, code)
    print('  ended after', round((time.time() - t) * 1000), 'ms')
    soon(manager, 4)
    ok('a new one starts at once', second.poll() is None and manager(), second.poll())
    running = second
    time.sleep(1.2)
    msg('workspace 8')
    time.sleep(.5)
    k('Win+7')
    running.kill()
    back('killed')
    running = start()
    msg('workspace 7')
    time.sleep(.5)
    ok('a guard whose program is gone gives back too', guard_late())
    back('after the late guard')
    running = start()


def guard_late():
    """The program is gone before its guard looks for it."""
    others = sp.run(['powershell', '-NoProfile', '-Command', f"(Get-CimInstance Win32_Process -Filter \"ParentProcessId={running.pid} and Name='orbit-wm.exe'\").ProcessId"], capture_output=True, text=True)
    pid = int(others.stdout.strip() or 0)
    p = k32.OpenProcess(1, 0, pid)
    k32.TerminateProcess(P(p), 1)
    running.kill()
    running.wait()
    gone = 4 * 0x0FFFFFF0  # no process has this number
    return pid and tell('--guard', str(gone)).returncode == 0


PARTS = [keys, titles, sizes, resizing, spiral, crowd, zoom, start_menu, outside, homes, play, bars, menu, game, desktop, tray, ends]


def main():
    global EXE, running
    args = sys.argv[1:]
    if '--exe' in args:
        i = args.index('--exe')
        EXE = os.path.abspath(args[i + 1])
        del args[i:i + 2]
    wrong = set(args) - {p.__name__ for p in PARTS}
    if wrong:
        sys.exit(f'no such part: {wrong}; there are {[p.__name__ for p in PARTS]}')
    pos = W.POINT()
    u.GetCursorPos(C.byref(pos))
    before = None
    if manager():
        pid = W.DWORD()
        u.GetWindowThreadProcessId(P(manager()), C.byref(pid))
        p, name, n = k32.OpenProcess(0x1000, 0, pid.value), C.create_unicode_buffer(500), W.DWORD(500)
        k32.QueryFullProcessImageNameW(P(p), 0, name, C.byref(n))
        before = name.value
        u.PostMessageW(P(manager()), 0x10, 0, 0)
        soon(lambda: not manager(), 5)
        time.sleep(.6)
    try:
        for part in PARTS:
            if args and part.__name__ not in args:
                continue
            began, bad = time.time(), len(failed)
            config(part in (keys, sizes))
            running = start()
            msg('workspace 8')
            time.sleep(.5)
            try:
                part()
            except Exception as e:
                ok(f'{part.__name__} went through', False, repr(e))
            finally:
                for x in (0x5B, 0x10, 0x11, 0x12):
                    key(x, True)
                for f in forms:
                    f.kill()
                forms.clear()
                time.sleep(.4)
                msg('workspace 1')
                tell('--stop')
                soon(lambda: not manager(), 5)
                time.sleep(.5)
            print(f"{'ok  ' if len(failed) == bad else 'FAIL'} {part.__name__}, {round(time.time() - began)} s")
    finally:
        if before:
            sp.run(['explorer.exe', before])  # not as a child of this
            soon(manager, 6)
        u.SetCursorPos(pos.x, pos.y)
    if os.path.exists(LOG):
        print('its log:\n' + open(LOG, encoding='utf8', errors='replace').read()[-1500:])
    print(f'{count - len(failed)} of {count} passed', failed or '')
    if before:
        print('the one from before runs again' if manager() else 'THE ONE FROM BEFORE DID NOT START AGAIN: ' + before)
    sys.exit(1 if failed else 0)


running = None
if __name__ == '__main__':
    main()
