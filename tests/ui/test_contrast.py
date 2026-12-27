"""Checks contrast on the web pages in every theme, light and dark (issue #258):
visible text at 4.5:1 (3:1 when large) against what's behind it, and fields'
edges at 3:1, with tests/ui/contrast.js. So a new color can't slip under it.

Usage: test_contrast.py <server url> <marionette port>
Run by tests/ui/run.sh, after test_ui.py, on the same server and Firefox.
"""
import json, os, sys, time, urllib.request
from marionette import Browser

url, port = sys.argv[1].rstrip("/"), int(sys.argv[2])
CHECK = open(os.path.join(os.path.dirname(__file__), "contrast.js")).read()
THEMES = ["wizard", "dragoon", "ranger", "paladin", "monk", "necromancer"]
PROJECT = "contrast-check"


def api(method, path, body=None):
    request = urllib.request.Request(
        url + path, method=method, headers={"content-type": "application/json"},
        data=json.dumps(body).encode() if body is not None else None)
    with urllib.request.urlopen(request) as f:
        return json.load(f)


api("POST", "/api/v1/projects", {"id": PROJECT, "template": "two-cells"})
run = api("POST", "/api/v1/runs", {"project": PROJECT, "replications": 3})
for _ in range(300):
    if api("GET", f"/api/v1/runs/{run['id']}")["status"] in ("done", "failed"):
        break
    time.sleep(0.2)

MODEL = "return document.querySelector('.diagram .object') !== null"
MODELING = f"/modeling?project={PROJECT}"
# (name, path, ready when, what to click first)
STATES = [
    ("projects", "/", "return document.querySelector('.door.project') !== null", None),
    ("modeling", MODELING, MODEL, None),
    ("object", MODELING, MODEL,
     "[...document.querySelectorAll('.diagram .object')][1].dispatchEvent(new MouseEvent('click', {bubbles: true}))"),
    ("formula", MODELING, MODEL,
     "document.querySelector('[data-object=arrivals]').dispatchEvent(new MouseEvent('click', {bubbles: true}));"
     "const i = document.querySelector('[data-set=due]'); i.focus(); i.value = 'max(n'; i.setSelectionRange(5, 5); i.dispatchEvent(new Event('input', {bubbles: true}))"),
    ("formula problem", MODELING, MODEL,
     "document.querySelector('[data-object=arrivals]').dispatchEvent(new MouseEvent('click', {bubbles: true}));"
     "const i = document.querySelector('[data-set=due]'); i.focus(); i.value = 'now + lots'; i.dispatchEvent(new Event('input', {bubbles: true}));"
     "document.activeElement.blur()"),
    ("components", MODELING, MODEL, "document.getElementById('show-components').click()"),
    ("definitions", MODELING, MODEL, "document.getElementById('show-definitions').click()"),
    ("appearance", MODELING, MODEL, "document.getElementById('show-appearance').click()"),
    ("decisions", MODELING, MODEL, "document.getElementById('show-decisions').click()"),
    ("history", MODELING, MODEL,
     "document.getElementById('show-runs').click();"
     "setTimeout(() => document.querySelector('#runs .run-item button:not(.trash)')?.click(), 500)"),
    ("simulation", f"/simulation?project={PROJECT}",
     "return document.querySelector('main')?.textContent.trim().length > 50", None),
    ("documentation", f"/documentation?project={PROJECT}",
     "return document.querySelector('main')?.textContent.trim().length > 20", None),
]

b = Browser(port)
b.call("WebDriver:SetWindowRect", {"width": 1400, "height": 950})
failures = []
for theme in THEMES:
    for mode in ["light", "dark"]:
        b.go(url + "/")
        b.js(f"localStorage.setItem('simulancer.theme', {theme!r}); localStorage.setItem('simulancer.mode', {mode!r})")
        for name, path, ready, setup in STATES:
            b.go(url + path)
            b.wait(ready, 20)
            if setup:
                b.js(setup)
                time.sleep(1.2)
            time.sleep(0.4)
            for f in b.js(CHECK):
                failures.append(f"{theme}/{mode}/{name}: {f['target']}: {f['detail']}")
# The report keeps its own colors, the same in every theme.
b.go(url + MODELING)
b.wait(MODEL, 20)
b.js("document.getElementById('show-runs').click()")
b.wait("return document.querySelector('#runs .run-item button:not(.trash)') !== null", 10)
b.js("document.querySelector('#runs .run-item button:not(.trash)').click()")
b.wait("return document.querySelector('iframe.report')?.contentDocument?.body?.textContent.length > 100", 30)
b.go(b.js("return document.querySelector('iframe.report').src"))
time.sleep(1)
for f in b.js(CHECK):
    failures.append(f"report: {f['target']}: {f['detail']}")

if failures:
    print(f"contrast: {len(failures)} failures")
    for f in failures:
        print("  " + f)
    sys.exit(1)
print(f"contrast: {len(THEMES) * 2 * len(STATES) + 1} pages checked, all at WCAG AA")
