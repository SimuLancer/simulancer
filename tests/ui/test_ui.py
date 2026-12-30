"""Drives the web pages through a Modeling session and a Simulation session in
Firefox (Marionette).

Usage: test_ui.py <server url> <marionette port> <screenshot dir>
Run by tests/ui/run.sh, which starts the server (on a new, empty data
folder) and Firefox.
"""
import json, os, pathlib, re, shutil, sys, time, urllib.request
from marionette import Browser

url, port, out = sys.argv[1].rstrip("/"), int(sys.argv[2]), sys.argv[3]
os.makedirs(out, exist_ok=True)

def check(condition, what):
    if not condition:
        raise AssertionError(what)

def click_text(selector, text):
    b.js(f"[...document.querySelectorAll({selector!r})].find(x => x.textContent.trim().startsWith({text!r})).click()")

def set_value(element_id, value, event="change"):
    b.js(f"const i = document.getElementById({element_id!r}); i.value = {value!r}; i.dispatchEvent(new Event({event!r}))")

def click_in_diagram(title):
    b.js(f"""[...document.querySelectorAll('.diagram .object, .diagram polyline.hit')]
             .find(r => r.querySelector('title')?.textContent.startsWith({title!r}))
             .dispatchEvent(new MouseEvent('click', {{bubbles: true}}))""")

def from_template(template, id=None):
    """Creates a project from a template through the API, like the New project form."""
    request = urllib.request.Request(url + "/api/v1/projects", method="POST",
        data=json.dumps({"id": id or template, "template": template}).encode(), headers={"content-type": "application/json"})
    urllib.request.urlopen(request).close()

def from_fixture(fixture, id=None):
    """Creates a project from tests/ui/fixtures/<fixture>.json through the API: a blank
    project, then one saved version with the fixture's model, layout, decisions,
    results and pages, published. The sessions that edit a model use these, so
    the templates can change without changing the sessions."""
    fx = json.load(open(os.path.join(os.path.dirname(__file__), "fixtures", fixture + ".json")))
    def post(path, body):
        request = urllib.request.Request(url + path, method="POST", data=json.dumps(body).encode(), headers={"content-type": "application/json"})
        urllib.request.urlopen(request).close()
    id = id or fixture
    post("/api/v1/projects", {"id": id, "name": fx["name"]})
    post(f"/api/v1/projects/{id}/save", {"changes": fx["changes"], "layout": fx["layout"], "decisions": fx["decisions"],
        "results": fx["results"], "pages": fx["pages"], "message": "Started from a fixture"})
    post(f"/api/v1/projects/{id}/publish", {})

def leaving_asks():
    """Whether leaving the page now would ask first (the page cancels beforeunload)."""
    return b.js("const e = new Event('beforeunload', {cancelable: true}); window.dispatchEvent(e); return e.defaultPrevented")

def choices():
    return b.js("return [...document.querySelectorAll('.choice b')].map(x => x.textContent)")

b = Browser(port)
b.call("WebDriver:SetWindowRect", {"width": 1400, "height": 950})

# --- First run: no projects, so the page offers to start one. -------------------
b.go(url + "/")
b.wait("return document.querySelector('.creating h2')?.textContent === 'Start your first project'")
check(choices()[0] == "Blank" and "Bank branch" in choices(), f"blank and templates: {choices()}")
check(b.js("return document.querySelector('[data-from=\"\"]').classList.contains('selected')"), "blank by default")
b.js("document.getElementById('template-search').focus()")
set_value("template-search", "bank", "input")
b.wait("return document.querySelectorAll('.choice').length === 2")
check(choices() == ["Blank", "Bank branch"], f"search: {choices()}")
check(b.js("return document.activeElement.id") == "template-search", "typing keeps the focus")
set_value("template-search", "", "input")
b.js("document.querySelector('[data-tag=failures]').click()")
b.js("document.querySelector('[data-tag=attributes]').click()")
b.wait("return document.querySelectorAll('.choice').length === 3")
check(choices() == ["Blank", "Two cells", "Washing machine assembly line"], f"tags: {choices()}")
kinds = b.js("return [...document.querySelectorAll('.choices .kind h4')].map(x => x.textContent)")
check(kinds == ["Learn a concept", "Complete projects"], f"two kinds of template: {kinds}")
b.screenshot(f"{out}/0-first-run.png")

# The sessions below use two of the templates.
for template in ["two-cells", "bike-assembly"]:
    from_template(template)

# --- The landing page: the projects, each opened to edit or to run. -------------
b.go(url + "/")
b.wait("return document.querySelectorAll('.door.project').length === 2")
listed = b.js("return [...document.querySelectorAll('.door.project h2')].map(h => h.textContent)")
check(listed == ["Bike assembly", "Two cells"], f"projects listed: {listed}")
check(b.js("return document.querySelector('[data-project=two-cells] a[href=\"simulation?project=two-cells\"]')") is not None, "two cells can be run")
check(b.js("return document.querySelector('[data-project=two-cells] a[href=\"documentation?project=two-cells\"]')") is not None, "a third door: the documentation")
docs = "document.querySelector('a[aria-label=Help]')"
check(b.js(f"return {docs}?.href") == url + "/docs/" and b.js(f"return {docs}.target") == "_blank", "the documentation is a link away, on this server")
b.screenshot(f"{out}/1-landing.png")

# --- Build: a new project, drawn in the browser. ---------------------------------
def obj(name):
    return f"document.querySelector('[data-object=\"{name}\"]')"

def click_obj(name):
    b.js(f"{obj(name)}.dispatchEvent(new MouseEvent('click', {{bubbles: true}}))")

def define(item):
    """Opens a definition (part types, resources, schedules...) from the bar on the left."""
    if b.js("return document.getElementById('side-definitions').hidden"):
        b.js("document.getElementById('show-definitions').click()")
    b.wait(f"return document.getElementById('define-{item}')?.disabled === false", 10)
    b.js(f"document.getElementById('define-{item}').click()")

def conveyor_length(name):
    click_in_diagram(f"conveyor {name}:")
    b.wait(f"return document.querySelector('.panel h3')?.textContent === {name!r}")
    return b.js(f"return document.getElementById('f-conveyors-{name}-length').value")

b.js("document.getElementById('new-project').click()")
b.wait("return document.getElementById('new-name') !== null")
set_value("new-name", "Packing line", "input")
b.js("document.getElementById('create-project').click()")
b.wait("return document.getElementById('project-name')?.textContent === 'Packing line' && document.querySelector('.diagram > svg') !== null", 10)
check(b.js("return document.getElementById('project-name').textContent") == "Packing line", "project in the top bar")
check(b.js("return document.getElementById('projects')") is None, "no list of other projects while editing")
# The diagram takes the body: no title above it, no hint under it, down to the window's bottom.
check(b.js("return document.querySelector('#main .head')") is None, "no title and description above the diagram")
check(b.js("return document.querySelector('.diagram .hint')") is None, "no hint under the diagram")
check(b.js("const r = document.querySelector('.diagram').getBoundingClientRect(); return window.innerHeight - r.bottom < 40"),
      "the diagram fills the body down to the bottom")
check(b.js("return ['undo', 'redo'].every(id => document.getElementById(id).textContent === '' && document.getElementById(id).getAttribute('aria-label'))"),
      "undo and redo are arrows, named for screen readers")

b.js("document.getElementById('add-server').click()")
b.wait(f"return {obj('machine_2')} !== null")
set_value("f-name", "packer")
b.wait(f"return {obj('packer')} !== null && document.querySelector('.panel h3')?.textContent === 'packer'")

click_in_diagram("conveyor c2:")
b.wait("return document.querySelector('.panel h3')?.textContent === 'c2'")
b.js("document.getElementById('delete').click()")
b.wait("return ![...document.querySelectorAll('.diagram title')].some(t => t.textContent.startsWith('conveyor c2:'))")

for a, z in [("machine", "packer"), ("packer", "shipping")]:
    b.js("document.getElementById('connect').click()")
    click_obj(a)
    click_obj(z)
    b.wait(f"return [...document.querySelectorAll('.diagram title')].some(t => t.textContent === 'conveyor c_{a}_{z}: {a} → {z}')", 10)

before = conveyor_length("c_machine_packer")
# Drag the packer 4 m to the right: the conveyor's length follows the drawing.
b.js(f"""
  const r = {obj('packer')}, box = r.getBoundingClientRect(), px = document.querySelector('.diagram > svg').getScreenCTM().a;
  const at = (dx) => ({{ clientX: box.x + box.width / 2 + dx, clientY: box.y + box.height / 2, bubbles: true, button: 0 }});
  r.dispatchEvent(new PointerEvent('pointerdown', at(0)));
  window.dispatchEvent(new PointerEvent('pointermove', at(2 * px)));
  window.dispatchEvent(new PointerEvent('pointermove', at(4 * px)));
  window.dispatchEvent(new PointerEvent('pointerup', at(4 * px)));
""")
time.sleep(0.3)
after = conveyor_length("c_machine_packer")
check(float(after.split()[0]) > float(before.split()[0]) + 3, f"length follows the drawing: {before} -> {after}")
b.js("document.getElementById('undo').click()")
check(conveyor_length("c_machine_packer") == before, "undo restores the length")
b.js("document.getElementById('redo').click()")
check(conveyor_length("c_machine_packer") == after, "redo applies it again")

# --- Zoom and pan (#353): buttons, the wheel, a drag on an empty spot, a pinch; objects
# still drag by the plan's meters at any zoom, and the zoom outlives a redraw. -------------
VIEW = "(() => { const v = document.querySelector('.diagram > svg').viewBox.baseVal; return [v.x, v.y, v.width, v.height]; })()"
whole = b.js(f"return {VIEW}")
b.js("document.getElementById('zoom-in').click()")
check(abs(b.js(f"return {VIEW}")[2] - whole[2] / 1.25) < 1e-6, "+ zooms in a step")
b.js("document.getElementById('zoom-fit').click()")
check(b.js(f"return {VIEW}") == whole, "fit shows the whole model again")
stay = b.js("""
  const s = document.querySelector('.diagram > svg'), r = s.getBoundingClientRect();
  const [x, y] = [r.x + r.width * 0.25, r.y + r.height * 0.4];
  const model = () => { const pt = s.createSVGPoint(); pt.x = x; pt.y = y; const p = pt.matrixTransform(s.getScreenCTM().inverse()); return [p.x, p.y]; };
  const before = model(), w0 = s.viewBox.baseVal.width;
  s.dispatchEvent(new WheelEvent('wheel', { deltaY: -300, clientX: x, clientY: y, bubbles: true, cancelable: true }));
  const after = model();
  return [Math.hypot(after[0] - before[0], after[1] - before[1]), s.viewBox.baseVal.width / w0];
""")
check(stay[0] < 0.05 and stay[1] < 0.7, f"the wheel zooms around the pointer, within a pixel: {stay}")
panned = b.js("""
  const s = document.querySelector('.diagram > svg'), r = s.getBoundingClientRect(), k = s.getScreenCTM().a, x0 = s.viewBox.baseVal.x;
  const at = (x, id = 1, primary = true) => ({ pointerId: id, pointerType: 'touch', isPrimary: primary, clientX: x, clientY: r.y + 10, bubbles: true });
  s.dispatchEvent(new PointerEvent('pointerdown', at(r.x + 10)));
  window.dispatchEvent(new PointerEvent('pointermove', at(r.x + 40)));
  window.dispatchEvent(new PointerEvent('pointermove', at(r.x + 70)));
  window.dispatchEvent(new PointerEvent('pointerup', at(r.x + 70)));
  return Math.abs(s.viewBox.baseVal.x - (x0 - 60 / k));
""")
check(panned < 1e-6, f"dragging an empty spot pans ({panned})")
pinched = b.js("""
  const s = document.querySelector('.diagram > svg'), r = s.getBoundingClientRect(), w0 = s.viewBox.baseVal.width;
  const [cx, cy] = [r.x + r.width / 2, r.y + 10];
  const at = (x, id) => ({ pointerId: id, pointerType: 'touch', isPrimary: id === 1, clientX: x, clientY: cy, bubbles: true });
  s.dispatchEvent(new PointerEvent('pointerdown', at(cx - 50, 1)));
  s.dispatchEvent(new PointerEvent('pointerdown', at(cx + 50, 2)));
  window.dispatchEvent(new PointerEvent('pointermove', at(cx + 150, 2)));
  window.dispatchEvent(new PointerEvent('pointerup', at(cx + 150, 2)));
  window.dispatchEvent(new PointerEvent('pointerup', at(cx - 50, 1)));
  return w0 / s.viewBox.baseVal.width;
""")
check(abs(pinched - 2) < 0.01, f"two fingers moving apart zoom in ({pinched}x)")
zoomed = b.js(f"return {VIEW}")
b.js("renderEditor()")
check(b.js(f"return {VIEW}") == zoomed, "the zoom outlives a redraw of the diagram")
# Each copy of the model costs as much as the model is big: one per object made
# a click take 0.6 s with 1,000 objects.
copies = b.js("""
  const tree = currentTree(), copy = currentTree;
  let n = 0;
  currentTree = () => { n++; return copy(); };
  try { diagram(tree); } finally { currentTree = copy; }
  return n;
""")
check(copies == 0, f"the diagram draws from the model it's given, without copying it again ({copies} copies)")
moved = b.js(f"""
  const cx = () => +document.querySelector('.diagram [data-key="servers.packer"]').dataset.cx, x0 = cx();
  const r = {obj('packer')}, box = r.getBoundingClientRect(), px = document.querySelector('.diagram > svg').getScreenCTM().a;
  const at = (dx) => ({{ clientX: box.x + box.width / 2 + dx, clientY: box.y + box.height / 2, bubbles: true, button: 0 }});
  r.dispatchEvent(new PointerEvent('pointerdown', at(0)));
  window.dispatchEvent(new PointerEvent('pointermove', at(1 * px)));
  window.dispatchEvent(new PointerEvent('pointermove', at(2 * px)));
  window.dispatchEvent(new PointerEvent('pointerup', at(2 * px)));
  return cx() - x0;
""")
check(moved == 2, f"zoomed in, a drag moves an object by the plan's meters ({moved} m for 2 m)")
check(b.js(f"return {VIEW}") == zoomed, "dragging an object doesn't pan")
b.js("document.getElementById('undo').click()")
b.js(f"""const k = document.querySelector('.diagram [data-key][tabindex="0"]'); k.focus();
         k.dispatchEvent(new KeyboardEvent('keydown', {{ key: '0', bubbles: true, cancelable: true }}))""")
check(b.js(f"return {VIEW}") == whole, "0 on the diagram fits the whole model")

# Drag a sink from the Components panel onto the diagram: it lands where it was dropped.
def drag_new(button):
    """Presses `button` and moves to a point on the diagram, without letting go.
    Returns that point in meters, snapped, and whether the drop target shows."""
    return b.js(f"""
      const s = document.querySelector('.diagram > svg'), box = s.getBoundingClientRect();
      const [cx, cy] = [box.x + box.width * 0.3, box.y + box.height * 0.8];
      const pt = s.createSVGPoint(); pt.x = cx; pt.y = cy;
      const p = pt.matrixTransform(s.getScreenCTM().inverse());
      const src = document.getElementById({button!r}), from = src.getBoundingClientRect();
      const at = (x, y) => ({{ clientX: x, clientY: y, bubbles: true, button: 0 }});
      src.dispatchEvent(new PointerEvent('pointerdown', at(from.x + 10, from.y + 10)));
      window.dispatchEvent(new PointerEvent('pointermove', at(from.x + 40, from.y + 20)));
      window.dispatchEvent(new PointerEvent('pointermove', at(cx, cy)));
      window.dropAt = at(cx, cy);
      return [Math.round(p.x * 2) / 2, Math.round(p.y * 2) / 2,
              document.querySelector('.diagram.drop-target') !== null && document.querySelector('.add-ghost') !== null];
    """)

def let_go():
    b.js("window.dispatchEvent(new PointerEvent('pointerup', window.dropAt))")

x, z, lit = drag_new("add-sink")
check(lit, "the diagram lights up and a preview follows the pointer")
b.screenshot(f"{out}/2a-adding.png")
let_go()
b.wait(f"return {obj('exit')} !== null")
r = b.js(f"return {obj('exit')}.dataset.at.split(',').map(Number)")
check([round(v, 2) for v in r] == [x, z], f"dropped where the pointer was: {r} vs {[x, z]}")
check(b.js("return document.querySelector('.add-ghost') === null && document.querySelector('.drop-target') === null"), "the preview goes away")
check(b.js("return document.querySelector('.panel h3')?.textContent") == "exit", "the new object is selected")
b.js("document.getElementById('undo').click()")
b.wait(f"return {obj('exit')} === null")

drag_new("add-sink")
b.js("document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }))")
let_go()
time.sleep(0.3)
check(b.js(f"return {obj('exit')} === null && document.querySelector('.add-ghost') === null"), "Esc cancels the drag")

# Drag from an object's handle to the next one, then pick how they connect.
def drag_connection(a, z, then=""):
    """Drags from `a`'s handle onto `z` (or onto empty space if z is None) and lets go.
    Returns whether a dashed preview showed and `z` was marked as the target."""
    to = f"{obj(z)}.getBoundingClientRect()" if z else "(() => { const b = document.querySelector('.diagram > svg').getBoundingClientRect(); return { x: b.x + 4, y: b.bottom - 14, width: 0, height: 0 }; })()"
    return b.js(f"""
      const h = document.querySelector('[data-handle="{a}"]'), hb = h.getBoundingClientRect(), tb = {to};
      const at = (x, y) => ({{ clientX: x, clientY: y, bubbles: true, button: 0 }});
      const [tx, ty] = [tb.x + tb.width / 2, tb.y + tb.height / 2];
      h.dispatchEvent(new PointerEvent('pointerdown', at(hb.x + hb.width / 2, hb.y + hb.height / 2)));
      window.dispatchEvent(new PointerEvent('pointermove', at(hb.x + 30, hb.y + 10)));
      window.dispatchEvent(new PointerEvent('pointermove', at(tx, ty)));
      const shown = document.querySelector('.connect-preview') !== null && {f"{obj(z)}.parentElement.classList.contains('target')" if z else "true"};
      {then}
      window.dispatchEvent(new PointerEvent('pointerup', at(tx, ty)));
      return shown && document.querySelector('.connect-preview') === null && document.querySelector('.diagram .target') === null;
    """)

menu = "document.querySelector('.connect-menu')"
check(drag_connection("arrivals", "packer"), "a dashed line follows the pointer and the target is marked")
b.wait(f"return {menu} !== null")
check(b.js(f"return {menu}.querySelector('.title').textContent") == "arrivals → packer", "the menu says what it connects")
check(b.js(f"return {menu}.querySelector('[data-kind=transports]').disabled"), "no transport without vehicles")
b.screenshot(f"{out}/2a-connecting.png")
b.js("document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }))")
check(b.js(f"return {menu} === null"), "Esc closes the menu")
check(not b.js("return [...document.querySelectorAll('.diagram title')].some(t => t.textContent.startsWith('queue q_arrivals_packer'))"), "and connects nothing")

drag_connection("arrivals", "packer")
b.wait(f"return {menu} !== null")
b.js(f"{menu}.querySelector('[data-kind=queues]').click()")
b.wait("return [...document.querySelectorAll('.diagram title')].some(t => t.textContent === 'queue q_arrivals_packer: arrivals → packer')")
check(b.js(f"return {menu} === null && document.querySelector('.panel h3')?.textContent") == "q_arrivals_packer", "the new queue is selected")
b.js("document.getElementById('undo').click()")
b.wait("return ![...document.querySelectorAll('.diagram title')].some(t => t.textContent.startsWith('queue q_arrivals_packer'))")

drag_connection("machine", "arrivals")
drag_connection("machine", None)
time.sleep(0.2)
check(b.js(f"return {menu} === null"), "no menu over a source or empty space")
check(b.js("return document.querySelector('[data-handle=\"shipping\"]') === null"), "sinks have no handle")

# Sources and sinks look different; a selected server shows a ring apart from its own color.
check(b.js(f"return [{obj('arrivals')}.dataset.model, {obj('machine')}.dataset.model, {obj('shipping')}.dataset.model]") == ["dock", "machine", "dock"], "each kind of object has its default look")
click_obj("machine")
b.wait("return document.querySelector('.panel h3')?.textContent === 'machine'")
ring = b.js(f"const g = {obj('machine')}.parentElement, h = getComputedStyle(g.querySelector('.halo')); return [g.classList.contains('selected'), h.stroke, getComputedStyle({obj('machine')}).stroke]")
check(ring[0] and ring[1] not in ("none", "") and ring[2] in ("none", ""), f"selection is a ring around the server, not its outline: {ring}")

# What an object is drawn as is a layout change, offered for its kind and undone like any other.
check(b.js("return [...document.getElementById('f-drawn').options].map(o => o.value)") == ["machine", "lathe", "mill", "oven", "workstation", "counter", "kiosk"], "server looks")
set_value("f-drawn", "lathe")
b.wait(f"return {obj('machine')}.dataset.model === 'lathe'")
check(b.js("return document.getElementById('f-drawn').value") == "lathe", "the panel shows the new look")
b.js("document.getElementById('undo').click()")
b.wait(f"return {obj('machine')}.dataset.model === 'machine'")

click_obj("packer")
b.wait("return document.querySelector('.panel h3')?.textContent === 'packer'")
set_value("f-servers-packer-process_time-kind", "exponential")
b.wait("return document.getElementById('f-servers-packer-process_time')?.textContent === 'exponential(40 s)'")
# Another distribution keeps the numbers that mean the same in it.
steps = [("triangular", "triangular(40 s, 1.5 min, 2 min)"), ("pert", "pert(40 s, 1.5 min, 2 min)"),
         ("beta", "beta(alpha: 2, beta: 5, min: 40 s, max: 2 min)"), ("uniform", "uniform(40 s, 2 min)"), ("exponential", "exponential(40 s)")]
for kind, text in steps:
    set_value("f-servers-packer-process_time-kind", kind)
    b.wait(f"return document.getElementById('f-servers-packer-process_time')?.textContent === {text!r}")
    if kind == "beta":
        check(b.js("return document.getElementById('f-servers-packer-process_time-beta').value") == "5", "a beta's shapes are asked for")
        time.sleep(0.8)
        check(b.js("return document.querySelector('#properties .field.dist .message')") is None, "the model takes it")
        b.screenshot(f"{out}/2a-beta.png")
# A fixed time added to a distribution is its minimum: it stays with another one that starts at zero.
time_is = lambda text: b.wait(f"return document.getElementById('f-servers-packer-process_time')?.textContent === {text!r}")
fixed = "document.getElementById('f-servers-packer-process_time-fixed')"
set_value("f-servers-packer-process_time-fixed", "10 s")
time_is("10 s + exponential(40 s)")
check(b.js("return document.getElementById('f-servers-packer-process_time-kind').value") == "exponential", "it's still an exponential, not a formula")
set_value("f-servers-packer-process_time-kind", "gamma")
time_is("10 s + gamma(shape: 2, scale: 40 s)")
time.sleep(0.8)
check(b.js("return document.querySelector('#properties .field.dist .message')") is None, "the model takes a fixed time")
b.screenshot(f"{out}/2a-fixed-time.png")
set_value("f-servers-packer-process_time-scale", "20 s")
time_is("10 s + gamma(shape: 2, scale: 20 s)")
set_value("f-servers-packer-process_time-kind", "uniform")
time_is("uniform(10 s, 30 s)")
check(b.js(f"return {fixed}") is None, "a uniform has its own minimum")
set_value("f-servers-packer-process_time-kind", "exponential")
time_is("exponential(10 s)")
check(b.js(f"return {fixed}.value") == "", "without a fixed time, its field is empty")
set_value("f-servers-packer-process_time-mean", "40 s")
time_is("exponential(40 s)")
# What comes out of a change is a distribution the model takes: the min, the most likely and the max go up.
def put_time(text):
    b.js(f"setChange('servers.packer.process_time', {text!r})")
    time_is(text)
for start, kind, text in [
        ("5 min + gamma(2, 1 min)", "triangular", "triangular(5 min, 6 min, 8 min)"),
        ("5 min + gamma(2, 1 min)", "uniform", "uniform(5 min, 6 min)"),
        ("5 min + lognormal(mean: 2 min, sd: 1 min)", "beta", "beta(alpha: 2, beta: 5, min: 5 min, max: 7 min)"),
        ("5 min + uniform(60 s, 2 min)", "pert", "pert(360 s, 390 s, 7 min)"),
        ("5 min + discrete(1 min: 20%, 2 min: 80%)", "triangular", "triangular(5 min, 7.5 min, 10 min)"),
        ("5 min + gamma(2, 1 min)", "constant", "6 min"),
        ("uniform(5 min, 10 min)", "triangular", "triangular(5 min, 7.5 min, 10 min)"),
        ("exponential(4 h)", "triangular", "triangular(4 h, 6 h, 8 h)")]:
    put_time(start)
    set_value("f-servers-packer-process_time-kind", kind)
    time_is(text)
    time.sleep(0.8)
    check(b.js("return document.querySelector('#properties .field.dist .message')") is None, f"the model takes {text}, from {start}")
put_time("exponential(40 s)")
# Fit from data: the button opens the system's file dialog, which a test can't
# drive, so hand the dialog a file's contents directly.
check(b.js("return document.getElementById('f-servers-packer-process_time-fit') !== null"), "the picker offers a fit")
times = [38, 41, 36, 44, 39, 52, 40, 37, 43, 47, 35, 42, 39, 45, 41, 38, 50, 40, 36, 44, 42, 39, 46, 41, 37, 43, 40, 48, 38, 41]
csv = "order;seconds\n" + "\n".join(f"{i + 1};{t}" for i, t in enumerate(times))
b.js(f"fitDialog('Process time', 'servers.packer.process_time', 'packing.csv', {{ text: {csv!r} }})")
b.wait("return document.getElementById('fit-column') !== null")
set_value("fit-column", "seconds")
b.wait("return document.querySelectorAll('.fit-table tbody tr').length >= 6")
set_value("fit-unit", "s")
b.wait("return document.querySelector('.fit-table code')?.textContent.endsWith(' s)')")
check("30 values" in b.js("return document.querySelector('.fit-dialog').textContent"), "the dialog sums up the data")
b.screenshot(f"{out}/2a-fit.png")
best = b.js("return document.querySelector('.fit-table code').textContent")
b.js("document.querySelector('.fit-table button.primary').click()")
b.wait(f"return document.getElementById('f-servers-packer-process_time')?.textContent === {best!r}")
check(b.js("return document.querySelector('.fit-dialog') === null"), "using a fit closes the dialog")
b.js("document.getElementById('undo').click()")
b.wait("return document.getElementById('f-servers-packer-process_time')?.textContent === 'exponential(40 s)'")
# An Excel workbook (#217): with two sheets of data, the dialog asks which first.
import base64
book = base64.b64encode(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), "../../crates/cli/tests/data/plant.xlsx"), "rb").read()).decode()
b.js(f"fitDialog('Process time', 'servers.packer.process_time', 'plant.xlsx', {{ base64: {book!r} }})")
b.wait("return document.getElementById('fit-sheet') !== null")
check(b.js("return document.getElementById('fit-column')") is None, "a workbook's sheet comes before its column")
set_value("fit-sheet", "Times")
b.wait("return document.getElementById('fit-column') !== null")
set_value("fit-column", "minutes")
b.wait("return document.querySelectorAll('.fit-table tbody tr').length >= 6")
check("40 values" in b.js("return document.querySelector('.fit-dialog').textContent"), "the workbook's sheet is fitted")
b.screenshot(f"{out}/2a-fit-workbook.png")
b.js("document.querySelector('.fit-dialog .fit-actions button').click()")
b.wait("return document.querySelector('.fit-dialog') === null")
b.wait("return document.querySelector('.field.error') === null && !document.querySelector('.status:not(.ok)')", 10)
b.screenshot(f"{out}/2a-drawn.png")
set_value("save-message", "Packer after the machine", "input")
b.js("document.getElementById('save').click()")
b.wait("return document.getElementById('pending')?.textContent === 'all changes saved'", 10)
# Screen readers hear it (#259), and the project's name is the page's heading.
b.wait("return document.getElementById('announce-status')?.textContent.startsWith('Saved: Packer after the machine')", 5)
check(b.js("return document.querySelector('h1#project-name').textContent") == "Packing line", "the project's name is the h1")
check(b.js(f"return {obj('packer')} !== null"), "the drawing is saved with the layout")
check("Packer after the machine" in b.js("return document.querySelector('.versions').textContent"), "saved as a version")
b.js("document.getElementById('show-runs').click()")
check(b.js("return !document.getElementById('side-runs').hidden && document.querySelector('#side-runs h2').textContent === 'History'"), "History: runs and versions in the bar on the left")
check("Packer after the machine" in b.js("return document.querySelector('#side-runs .versions').innerText"), "the versions are listed there")
b.js("document.getElementById('show-components').click()")

# Part types: add one, mix it at the source, time it separately at the packer.
define("part-types")
b.wait("return document.getElementById('add-part-type') !== null")
b.js("document.getElementById('add-part-type').click()")
b.wait("return document.querySelector('[data-type=type_2]') !== null")
b.js("const i = document.querySelector('[data-type=type_2]'); i.value = 'box'; i.dispatchEvent(new Event('change'))")
b.wait("return document.querySelector('[data-type=box]') !== null")
# Units in one part (#318): a box of 12, for results per unit; 0 is refused.
set_value("f-units-box", "0")
b.wait("return document.getElementById('f-units-box')?.classList.contains('error') && document.getElementById('f-units-box').title.includes('1 or more')", 10)
set_value("f-units-box", "12")
b.wait("return document.getElementById('f-units-box')?.value === '12' && !document.getElementById('f-units-box').classList.contains('error')", 10)
click_obj("arrivals")
b.wait("return document.getElementById('mix') !== null")
b.js("document.getElementById('mix').click()")
b.wait("return document.querySelector('[data-share=box]') !== null")
b.js("const i = document.querySelector('[data-share=box]'); i.value = '0.3'; i.dispatchEvent(new Event('change'))")
b.js("const i = document.querySelector('[data-share=part]'); i.value = '0.7'; i.dispatchEvent(new Event('change'))")
click_obj("packer")
b.wait("return document.getElementById('per-type') !== null")
b.js("document.getElementById('per-type').click()")
b.wait("return document.getElementById('f-servers-packer-process_time-box-kind') !== null")
set_value("f-servers-packer-process_time-box-mean", "90 s")
b.wait("return document.getElementById('f-servers-packer-process_time-box')?.textContent === 'exponential(90 s)'")
b.wait("return document.querySelector('.field.error') === null && !document.querySelector('.status:not(.ok)')", 10)
b.screenshot(f"{out}/2b-part-types.png")
# A shared operator for the machine and the packer, made a decision.
define("resources")
b.wait("return document.getElementById('add-resource') !== null")
b.js("document.getElementById('add-resource').click()")
b.wait("return document.querySelector('[data-resource=operator]') !== null")
check(b.js("return document.querySelector('.panel h3').textContent") == "Resources", "a definition opens in the panel")
check(b.js("return document.getElementById('define-resources').textContent") == "Resourcesoperator", "definitions list what the model has")
check(b.js("return document.getElementById('delete').disabled"), "a definition isn't deleted from the toolbar")
b.screenshot(f"{out}/2d-definitions.png")
for machine in ["machine", "packer"]:
    click_obj(machine)
    b.wait(f"return document.querySelector('.panel h3')?.textContent === '{machine}' && document.querySelector('[data-need=operator]') !== null")
    b.js("const i = document.querySelector('[data-need=operator]'); i.value = '1'; i.dispatchEvent(new Event('change'))")
    b.wait(f"return document.querySelector('[data-need=operator]')?.value === '1'")
define("resources")
b.wait("return document.querySelector('[data-expose=\"resources.operator.capacity\"]') !== null")
b.js("document.querySelector('[data-expose=\"resources.operator.capacity\"]').click()")
b.wait("return document.querySelector('[data-decision-id=operator_units_available]') !== null", 10)
b.js("document.getElementById('close-run')?.click()")
b.wait("return document.querySelector('.diagram > svg') !== null")
b.wait("return document.querySelector('.field.error') === null && !document.querySelector('.status:not(.ok)')", 10)
# A day shift for the packer.
define("schedules")
b.wait("return document.getElementById('add-schedule') !== null")
b.js("document.getElementById('add-schedule').click()")
b.wait("return document.querySelector('[data-schedule=day_shift]') !== null")
b.js("const i = document.querySelector('[data-shifts=day_shift]'); i.value = '06:00-14:00, 14:00-22:00'; i.dispatchEvent(new Event('change'))")
b.wait("return document.querySelector('[data-shifts=day_shift]')?.value === '06:00-14:00, 14:00-22:00'")
click_obj("packer")
b.wait("return document.getElementById('f-servers-packer-schedule') !== null")
set_value("f-servers-packer-schedule", "day_shift")
b.wait("return document.getElementById('f-servers-packer-schedule')?.value === 'day_shift'")
# The server's properties are in sections; the ones it uses are open, with a summary.
section = lambda id: f"document.querySelector('#properties details[data-section={id}]')"
check(b.js(f"return {section('process')}.open && {section('resources')}.open && {section('availability')}.open"), "used sections start open")
check(b.js(f"return {section('resources')}.querySelector('summary').textContent") == "Resources · operator", "the summary says what's inside")
check(b.js(f"return {section('availability')}.querySelector('summary').textContent") == "Availability · day_shift", "schedule in the summary")
check(b.js(f"return {section('cost')}.open") is False, "an unused section starts closed")
b.js(f"{section('resources')}.open = false")
time.sleep(0.2)
click_obj("machine")
b.wait("return document.querySelector('.panel h3')?.textContent === 'machine'")
check(b.js(f"return {section('resources')}.open") is False, "a section closed by hand stays closed for the other servers")
b.js(f"{section('resources')}.open = true")
time.sleep(0.2)
b.screenshot(f"{out}/2e-sections.png")
# Hiding the panel gives the diagram the width; a double click brings it back.
width = "document.querySelector('.diagram > svg').getBoundingClientRect().width"
before = b.js(f"return {width}")
b.js("document.getElementById('panel-close').click()")
b.wait("return document.getElementById('properties') && getComputedStyle(document.getElementById('properties')).display === 'none'")
check(b.js("return document.getElementById('panel-toggle').getAttribute('aria-expanded')") == "false", "the top bar's button shows the panel is closed")
check(b.js(f"return {width}") > before + 200, "a hidden panel makes the diagram wider")
check(b.js("return localStorage.getItem('modeling.panel')") == "closed", "the browser remembers it")
b.screenshot(f"{out}/2f-panel-hidden.png")
click_obj("packer")
time.sleep(0.3)
check(b.js("return getComputedStyle(document.getElementById('properties')).display") == "none", "a click only selects while the panel is hidden")
b.js(f"{obj('packer')}.dispatchEvent(new MouseEvent('click', {{bubbles: true, detail: 2}}))")
b.wait("return getComputedStyle(document.getElementById('properties')).display !== 'none' && document.querySelector('.panel h3')?.textContent === 'packer'")
check(b.js("return document.getElementById('panel-toggle').getAttribute('aria-expanded')") == "true", "a double click opens the panel")
b.js("document.getElementById('panel-toggle').click()")
b.wait("return getComputedStyle(document.getElementById('properties')).display === 'none'")
b.js("document.getElementById('panel-toggle').click()")
b.wait("return getComputedStyle(document.getElementById('properties')).display !== 'none'")
time.sleep(0.5)
b.wait("return document.querySelector('.field.error') === null && !document.querySelector('.status:not(.ok)')", 10)
set_value("save-message", "Boxes too", "input")
b.js("document.getElementById('save').click()")
b.wait("return document.getElementById('pending')?.textContent === 'all changes saved'", 10)
check(b.js("return document.querySelector('.panel h3').textContent") == "packer", "saving keeps what's open")
b.js("document.getElementById('run').click()")
b.wait("return document.querySelector('iframe.report') !== null", 60)
time.sleep(1)
check(b.js("return document.getElementById('announce-status').textContent") == "Run done: its report is open.", "the run's end is announced")
check(b.js("return [...document.querySelectorAll('.results-bar button[aria-pressed]')].map(x => x.textContent + ':' + x.getAttribute('aria-pressed')).join()") == "Report:true,Animation:false",
      "Report and Animation say which one shows")
# The report opens from Recent runs, which shows the new run selected (#168).
check(not b.js("return document.getElementById('side-runs').hidden"), "a run opens Recent runs")
check(b.js("return document.querySelector('#runs .run-item button.current') !== null"), "with the new run selected")
check(b.js("return document.querySelector('.tabs') === null"), "no tabs on the Modeling page (#170)")
check(b.js("return document.getElementById('properties').hidden && document.getElementById('panel-toggle').disabled"), "no properties panel beside a report")
# Hiding the side panel keeps the report; the close button goes back to the model.
b.js("document.getElementById('show-runs').click()")
check(b.js("return document.getElementById('side').hidden && document.querySelector('iframe.report') !== null"), "the report stays without the side panel")
b.js("document.getElementById('close-run').click()")
b.wait("return document.querySelector('.diagram > svg') !== null && document.querySelector('iframe.report') === null", 10)
b.js("document.getElementById('show-runs').click()")
b.wait("return document.querySelector('#runs .run-item button:not(.trash)') !== null", 10)
check(b.js("return document.querySelector('#runs .run-item button.current') === null"), "nothing selected once the report is closed")
b.js("document.querySelector('#runs .run-item button:not(.trash)').click()")
b.wait("return document.querySelector('iframe.report') !== null", 30)
time.sleep(1)
measures = b.js("return document.querySelector('iframe.report').contentDocument.body.textContent")
check("throughput of box" in measures, "per-type measures in the report")
check("waiting for resources" in measures and "operator" in measures, "resource measures in the report")
check("off shift" in measures, "schedule measures in the report")
# Two machines in a row: the report draws the line's V-graph (the packer's time is by part type).
report_doc = "document.querySelector('iframe.report').contentDocument"
check(b.js(f"return [...{report_doc}.querySelectorAll('h2')].some(h => h.textContent === \"The line's V-graph\")"), "a line's report has its V-graph")
check("process time depends on the part type" in measures and b.js(f"return {report_doc}.querySelectorAll('.vg-machines tbody tr').length") == 2, "the V-graph says what it can't know")
# A narrow interval keeps a significant digit instead of reading ± 0.0 (#228);
# below the sixth decimal it's rounding noise, shown as zero.
# (wrappedJSObject: the page's own globals, past Marionette's sandbox.)
zero_ci = b.js("""const f = document.querySelector('iframe.report').contentWindow, w = f.wrappedJSObject || f;
  return w.eval('data.measures').filter(m => m.half_width * w.formatFor(m).scale >= 5e-7).map(m => w.ci(m)).filter(t => /^± 0([.,]0*)?( |%|$)/.test(t))""")
check(not zero_ci, f"no nonzero interval shows as zero: {zero_ci}")
# New projects record an animation.
click_text(".results-bar button", "Animation")
b.wait("return document.querySelector('.animation canvas') !== null", 30)
# Without recording, the Animation tab says how to turn it on.
b.js("document.getElementById('close-run')?.click()")
b.wait("return document.querySelector('.diagram > svg') !== null")
define("experiment")
b.wait("return document.getElementById('f-event-log')?.checked === true")
b.js("const c = document.getElementById('f-event-log'); c.checked = false; c.dispatchEvent(new Event('change'))")
# The events for analysis only: Parquet, which the animation doesn't read.
b.js("const c = document.getElementById('f-event-log-parquet'); c.checked = true; c.dispatchEvent(new Event('change'))")
b.wait("return document.getElementById('pending')?.textContent.includes('1 unsaved change')")
b.js("document.getElementById('run').click()")
b.wait("return document.querySelector('iframe.report') !== null", 60)
downloads = b.js("return [...document.querySelectorAll('.results-bar a')].map(a => a.textContent)")
check("events.parquet" in downloads and "replications.parquet" in downloads and "events.jsonl" not in downloads, f"Parquet downloads: {downloads}")
click_text(".results-bar button", "Animation")
b.wait("return document.getElementById('no-animation')?.textContent.includes('Record an animation')", 10)

# --- Engineer: edit, save a version, publish, run. ----------------------------
# The bike assembly: an assembly with its kit, a batch oven.
# Not published yet: the list says so, and the Simulation page explains it.
b.go(url + "/")
b.wait("return document.querySelector('[data-project=packing-line]') !== null")
check(b.js("return document.querySelector('[data-project=packing-line] a[href^=simulation]')") is None, "unpublished projects can't be run yet")
b.go(url + "/simulation?project=packing-line")
b.wait("return document.body.textContent.includes(\"Packing line isn't published yet\")")
b.go(url + "/modeling?project=bike-assembly")
b.wait("return document.getElementById('project-name')?.textContent === 'Bike assembly' && document.querySelector('.diagram > svg') !== null")
click_obj("assembly")
b.wait("return document.querySelector('[data-kit=wheel]') !== null")
check(b.js("return document.querySelector('[data-kit=wheel]').value") == "2", "two wheels per kit")
check(b.js("return document.getElementById('f-kind').value") == "assembly", "assembly kind")
# A kit can be the parts one split made (#321): no recipe then, any type keeps the clock.
b.js("document.getElementById('f-assembles-group').click()")
b.wait("return document.querySelector('[data-kit=wheel]') === null && document.getElementById('f-assembles-group').checked")
check(b.js("return [...document.getElementById('f-keeps-clock').options].length") > 2, "a group kit's clock can be any type")
b.js("document.getElementById('undo').click()")
b.wait("return document.querySelector('[data-kit=wheel]')?.value === '2'", 10)
# A count can be a formula over the part the kit is timed from (#316), a plain number, not a time.
kit_count = "const i = document.querySelector('[data-kit=wheel]'); i.value = {!r}; i.dispatchEvent(new Event('change'))"
b.js(kit_count.format("1 + 1"))
b.wait("return document.querySelector('[data-kit=wheel]')?.value === '1 + 1'", 10)
time.sleep(1)
check(b.js("return document.querySelector('.group.field.error')") is None, "a count from a formula")
b.js(kit_count.format("2 min"))
b.wait("return document.querySelector('.group.field.error .message')?.textContent.includes('which gives a time')", 10)
b.js("document.getElementById('undo').click()")
b.js("document.getElementById('undo').click()")
b.wait("return document.querySelector('[data-kit=wheel]')?.value === '2' && !document.querySelector('.group.field.error')", 10)
click_obj("oven")
b.wait("return document.getElementById('f-servers-oven-batch')?.value === '8'")
check(b.js("return document.getElementById('f-servers-oven-max_wait')?.placeholder") == "waits for a full batch", "a batch can start after a longest wait")
b.screenshot(f"{out}/2c-bikes.png")
b.go(url + "/")
b.wait("return document.querySelector('[data-project=two-cells]') !== null")
click_text("[data-project=two-cells] a", "Modeling")
b.wait("return document.getElementById('project-name')?.textContent === 'Two cells' && document.querySelector('.diagram > svg') !== null")
check("published v1" in b.js("return document.querySelector('.versions').textContent"), "v1 in versions")
b.screenshot(f"{out}/2-modeling.png")

# The diagram from the keyboard (#257): one Tab stop, arrows between objects and
# connections, Enter selects, Escape comes back from the panel, Shift and an arrow
# moves, Delete deletes, and Connect works with Enter. Each change is undone.
def key(k, *held):
    down = [{"type": "keyDown", "value": h} for h in held]
    up = [{"type": "keyUp", "value": h} for h in reversed(held)]
    b.call("WebDriver:PerformActions", {"actions": [{"type": "key", "id": "kb", "actions":
        down + [{"type": "keyDown", "value": k}, {"type": "keyUp", "value": k}] + up}]})
    b.call("WebDriver:ReleaseActions")
    time.sleep(0.2)
TAB, ENTER, ESC, DELETE, RIGHT, SHIFT, CTRL = "\ue004", "\ue007", "\ue00c", "\ue017", "\ue014", "\ue008", "\ue009"
FOCUS = "return document.activeElement.getAttribute('data-key')"
check(b.js("return document.querySelector('.diagram > svg').getAttribute('role')") == "group", "the diagram is a group, not an image")
check(b.js("return document.querySelectorAll('.diagram [data-key][tabindex=\"0\"]').length") == 1, "one Tab stop in the diagram")
b.js("document.getElementById('save-message').focus()")
for _ in range(12):
    key(TAB)
    if b.js(FOCUS):
        break
check(b.js(FOCUS) is not None, "Tab reaches the diagram")
b.js("document.querySelector('.diagram [data-key=\"servers.mill_a\"]').focus()")
key(RIGHT)
check(b.js(FOCUS) not in (None, "servers.mill_a"), f"an arrow goes on to the next: {b.js(FOCUS)}")
b.js("document.querySelector('.diagram [data-key=\"servers.mill_a\"]').focus()")
key(ENTER)
b.wait("return document.querySelector('.panel h3')?.textContent === 'mill_a'", 10)
check(b.js(FOCUS) == "servers.mill_a" and b.js("return document.activeElement.getAttribute('aria-pressed')") == "true", "Enter selects, and the focus stays")
b.js("document.querySelector('#properties input').focus()")
key(ESC)
check(b.js(FOCUS) == "servers.mill_a", "Escape goes back from the panel to the diagram")
at = lambda: b.js("return document.querySelector('.diagram [data-object=mill_a]').getAttribute('data-at')")
before = at()
key(RIGHT, SHIFT)
moved = at()
check(moved != before and float(moved.split(",")[0]) == float(before.split(",")[0]) + 0.5, f"Shift and an arrow move it a grid step: {before} -> {moved}")
key("z", CTRL)
check(at() == before, "and that's undone like a drag")
b.js("document.querySelector('.diagram [data-key=\"servers.inspect\"]').focus()")
key(DELETE)
b.wait("return document.querySelector('.diagram [data-object=inspect]') === null", 10)
check(b.js(FOCUS) is not None, "after Delete, the focus stays in the diagram")
key("z", CTRL)
b.wait("return document.querySelector('.diagram [data-object=inspect]') !== null", 10)
if not b.js("return document.getElementById('connect-queue').checkVisibility()"):
    b.js("document.getElementById('show-components').click()")
b.js("document.getElementById('connect-queue').focus()")
key(ENTER)
check(b.js(FOCUS) is not None, "choosing a kind to connect from the keyboard goes on to the diagram")
b.js("document.querySelector('.diagram [data-key=\"servers.mill_a\"]').focus()")
key(ENTER)
b.js("document.querySelector('.diagram [data-key=\"sinks.shipping\"]').focus()")
key(ENTER)
b.wait("return [...document.querySelectorAll('.diagram [data-connection]')].some(c => c.getAttribute('aria-label').startsWith('queue') && c.getAttribute('aria-label').endsWith('mill_a → shipping'))", 10)
b.screenshot(f"{out}/2-keyboard.png")
key("z", CTRL)
b.wait("return document.getElementById('save').disabled", 10)

click_in_diagram("conveyor c_a:")
b.wait("return document.querySelector('.panel h3')?.textContent === 'c_a'")
b.js("const i = document.getElementById('f-conveyors-c_a-speed'); i.value = '5 min'; i.dispatchEvent(new Event('change'))")
b.wait("return document.querySelector('.field.error .message') !== null", 10)
message = b.js("return document.querySelector('.field.error .message').textContent")
check("is a time, but a speed is expected" in message, f"field error: {message}")
check(b.js("return document.getElementById('save').disabled") is False, "save enabled with changes")
b.screenshot(f"{out}/3-error.png")
b.js("document.querySelector('.field.error .reset').click()")
b.wait("return document.querySelector('.field.error') === null", 10)

# Expose mill A's capacity (not written in the model: its default is added).
click_in_diagram("server mill_a")
b.wait("return document.querySelector('.panel h3')?.textContent === 'mill_a'")
b.js("document.querySelector('[data-expose=\"servers.mill_a.capacity\"]').click()")
b.wait("return document.querySelector('[data-decision-id=mill_a_capacity]') !== null")
b.js("const i = document.querySelector('[data-bound=\"mill_a_capacity.max\"]'); i.value = '2'; i.dispatchEvent(new Event('change'))")
b.wait("return document.getElementById('decision-mill_a_capacity')?.textContent.includes('1 to 2')", 10)
check(b.js("return document.getElementById('decision-problems')") is None, "no problems with the new decision")
check(b.js("return document.getElementById('tab-decisions')") is None, "decisions are in the bar on the left, not a tab")
check(not b.js("return document.getElementById('side-decisions').hidden"), "a new decision opens the Decisions list")
check(b.js("return document.getElementById('decision-mill_a_capacity').classList.contains('current')"), "and is selected there")
b.screenshot(f"{out}/4-decision.png")
# A problem that stops publishing: listed over the decisions, and a dot on the icon.
b.js("const i = document.querySelector('[data-bound=\"mill_a_capacity.max\"]'); i.value = '0'; i.dispatchEvent(new Event('change'))")
b.wait("return document.getElementById('decision-problems') !== null && document.getElementById('show-decisions').classList.contains('alert')", 10)
b.screenshot(f"{out}/4-decision-problem.png")
b.js("const i = document.querySelector('[data-bound=\"mill_a_capacity.max\"]'); i.value = '2'; i.dispatchEvent(new Event('change'))")
b.wait("return document.getElementById('decision-problems') === null && !document.getElementById('show-decisions').classList.contains('alert')", 10)
# The results shown on the Simulation page are edited in the panel too.
b.js("document.getElementById('decision-results').click()")
b.wait("return document.getElementById('results-shown') !== null && document.getElementById('add-result') !== null", 10)
b.screenshot(f"{out}/4-results-shown.png")
b.js("document.getElementById('decision-mill_a_capacity').click()")
b.wait("return document.querySelector('[data-decision-id=mill_a_capacity]') !== null", 10)

# Offer a faster shipping conveyor as an option instead of changing the model.
b.js("document.getElementById('close-run')?.click()")
b.wait("return document.querySelector('.diagram > svg') !== null")
click_in_diagram("conveyor c_ship:")
b.wait("return document.querySelector('.panel h3')?.textContent === 'c_ship'")
# A conveyor can be only a travel time (#322), and back with one undo.
before = b.js("return document.getElementById('pending').textContent")
b.js("document.getElementById('f-conveyor-path').click()")
b.wait("return document.getElementById('f-conveyors-c_ship-travel_time')?.value === '1 min'", 10)
check(b.js("return document.getElementById('f-conveyors-c_ship-length') === null"), "a path has no length field")
b.js("document.getElementById('undo').click()")
b.wait("return document.getElementById('f-conveyors-c_ship-length') !== null", 10)
check(b.js("return document.getElementById('pending').textContent") == before, "undo puts the belt back")
b.js("const i = document.getElementById('f-conveyors-c_ship-speed'); i.value = '0.6 m/s'; i.dispatchEvent(new Event('change'))")
b.wait("return document.getElementById('offer') !== null")
b.js("document.getElementById('offer').click()")
b.js("const s = document.getElementById('offer-decision'); s.value = ''; s.dispatchEvent(new Event('change'))")
b.wait("return document.getElementById('offer-new-label') !== null")
b.js("const i = document.getElementById('offer-new-label'); i.value = 'Shipping conveyor'; i.dispatchEvent(new Event('input'))")
b.js("const i = document.getElementById('offer-option-label'); i.value = 'Faster belt (0.6 m/s)'; i.dispatchEvent(new Event('input'))")
b.screenshot(f"{out}/4a-offer.png")
b.js("document.getElementById('offer-confirm').click()")
b.wait("return document.querySelector('[data-decision-id=shipping_conveyor]') !== null", 10)
b.wait("return document.getElementById('decision-shipping_conveyor')?.textContent.includes('Faster belt (0.6 m/s)')", 10)
pending = b.js("return document.getElementById('pending').textContent")
check(pending == "1 unsaved change, unsaved decision edits", f"the capacity default stays in the model: {pending}")
check(b.js("return document.getElementById('publish').disabled") is True, "can't publish with unsaved changes")
check(not b.js("return document.getElementById('content').textContent").startswith("null") and "null" not in b.js("return [...document.getElementById('content').childNodes].filter(n => n.nodeType === 3).map(n => n.textContent).join('')"), "no stray text")
b.screenshot(f"{out}/4b-managers.png")
b.js("const m = document.getElementById('save-message'); m.value = 'Mill A capacity and shipping belt as decisions'; m.dispatchEvent(new Event('input'))")
b.js("document.getElementById('save').click()")
b.wait("return document.getElementById('pending')?.textContent === 'all changes saved'", 10)
b.js("document.getElementById('publish').click()")
b.wait("return document.querySelector('.status.ok')?.textContent.startsWith('Published v2')", 10)
b.js("document.getElementById('close-run')?.click()")
b.wait("return document.querySelector('.versions .pill')?.textContent === 'published v2'", 10)
versions = b.js("return document.querySelector('.versions').textContent")
check("Mill A capacity and shipping belt as decisions" in versions, f"saved version listed: {versions}")
b.screenshot(f"{out}/4-published.png")

b.js("document.getElementById('run').click()")
b.wait("return document.querySelector('iframe.report') !== null", 60)
time.sleep(1.5)
title = b.js("return document.querySelector('iframe.report').contentDocument.querySelector('h1')?.textContent")
check(title == "two-cells", f"report title: {title}")
downloads = b.js("return [...document.querySelectorAll('.results-bar a')].map(a => a.textContent)")
check(downloads == ["Excel", "summary.json", "replications.csv", "replications.parquet", "events.jsonl", "layout.json", "model.yaml"], f"downloads: {downloads}")
b.screenshot(f"{out}/5-report.png")
click_text(".results-bar button", "Animation")
b.wait("return document.querySelector('.animation canvas') !== null", 30)
time.sleep(4)
clock = b.js("return document.querySelector('.overlay .clock').textContent")
check(clock.startswith("day 1  00:0") and clock != "day 1  00:00:00", f"animation clock: {clock}")
b.screenshot(f"{out}/6-animation.png")
check(b.js("return [...document.querySelectorAll('.results-bar button')].map(x => x.textContent)") == ["Report", "Animation"], "results: report and animation, no 3D placeholder")
# Recording the animation (#222): a video file of what plays, with the clock drawn in.
b.js("window.__videos = []; const make = URL.createObjectURL; URL.createObjectURL = blob => { window.__videos.push([blob.size, blob.type]); return make(blob); }; HTMLAnchorElement.prototype.click = function () {}")
b.js("document.getElementById('record').click()")
b.wait("return document.getElementById('record').textContent === 'Stop recording'", 10)
time.sleep(2.5)
b.screenshot(f"{out}/6b-recording.png")
b.js("document.getElementById('record').click()")
b.wait("return window.__videos.length === 1", 10)
size, kind = b.js("return window.__videos[0]")
check(size > 10000 and kind in ("video/webm", "video/mp4"), f"the recording is a video: {size} bytes, {kind}")
check(b.js("return document.getElementById('record').textContent") == "Record", "recording stops")

# --- Recent runs: the trash deletes the open run and its results. ---------------
if b.js("return document.getElementById('side-runs').hidden"):
    b.js("document.getElementById('show-runs').click()")
runs_before = b.js("return document.querySelectorAll('#runs .run-item').length")
when = b.js("return document.querySelector('#runs .run-item .sub').textContent")
check(not re.fullmatch(r"\d+-\d+", when) and str(time.localtime().tm_year) in when, f"runs show when they were asked for: {when}")
b.js("window.confirm = () => true; document.querySelector('#runs .run-item button.current + .trash').click()")
b.wait(f"return document.querySelectorAll('#runs .run-item').length === {runs_before - 1}")
check(b.js("return document.querySelector('iframe.report') === null"), "deleting the open run closes its results")
b.js("document.getElementById('show-components').click()")  # the page remembers the open panel

# --- Manager: builds scenarios from the decisions, compares them. ---------------
b.go(url + "/")
b.wait("return document.querySelector('[data-project=two-cells]') !== null")
card = b.js("return document.querySelector('[data-project=two-cells]').textContent")
check("Published v2" in card, f"the list shows v2: {card}")
click_text("[data-project=two-cells] a", "Simulation")
b.wait("return document.getElementById('project-name')?.textContent === 'Two cells'")
check("Mill A capacity and shipping belt" in b.js("return document.getElementById('version').textContent"), "version message shown")
check(b.js("return document.querySelector('.diagram, #save, #publish')") is None, "no engineer tools on the manager page")
listed = b.js("return document.querySelector('dl.decisions').textContent")
check("Inspectors" in listed and "Shipping conveyor" in listed and "mill_a: Capacity" in listed, f"decisions listed: {listed}")
check(b.js("return document.getElementById('compare').disabled") is True, "nothing to compare yet")
b.screenshot(f"{out}/7-simulation.png")

def set_decision(decision, value):
    b.js(f"const c = document.querySelector('[data-decision={decision}]'); c.value = {value!r}; c.dispatchEvent(new Event('change'))")

b.js("document.getElementById('new-scenario').click()")
b.wait("return document.getElementById('scenario-form') !== null")
set_decision("inspectors", "2")
b.wait("return document.getElementById('scenario-name').placeholder === 'Inspectors: 2'")
b.screenshot(f"{out}/8-new-scenario.png")
b.js("document.getElementById('save-scenario').click()")
b.wait("return document.querySelectorAll('.scenario').length === 1", 10)

b.js("document.getElementById('new-scenario').click()")
b.wait("return document.getElementById('scenario-form') !== null")
set_decision("mill_b_repairs", "faster_crew")
b.js("const n = document.getElementById('scenario-name'); n.value = 'Faster repairs'; n.dispatchEvent(new Event('input'))")
b.js("document.getElementById('save-scenario').click()")
b.wait("return document.querySelectorAll('.scenario').length === 2", 10)
check(b.js("return document.querySelectorAll('.scenario input:checked').length") == 2, "new scenarios are selected")

b.js("document.getElementById('compare').click()")
b.wait("return document.querySelector('.compare-table') !== null", 180)
sentences = b.js("return [...document.querySelectorAll('.sentence')].map(x => x.textContent)")
check(len(sentences) == 6, f"three results for each of two scenarios: {sentences}")
lead = [s for s in sentences if s.startswith("Lead time: ")]
check(len(lead) == 2 and all("between" in s or "no clear change" in s for s in lead), f"lead time sentences: {lead}")
# Two scenarios: "Which does best" ranks them, in place of the per-result headline.
headline = b.js("return document.querySelector('.ranking')?.textContent")
check(headline and "Lead time: Faster repairs does best, clearly better than each of the other 2" in headline, f"ranking: {headline}")
# announce() sets the text 100 ms after clearing it.
b.wait("return document.getElementById('announce-status')?.textContent.startsWith('Comparison done. ')", 5)
said = b.js("return document.getElementById('announce-status').textContent")
check(said.startswith("Comparison done. ") and "Faster repairs does best" in said, f"the comparison's result is announced: {said}")
b.screenshot(f"{out}/9-comparison.png")
# The comparison as an Excel workbook (#218): an .xlsx file, a zip.
xlsx = b.js("return document.getElementById('comparison-excel')?.href")
check(xlsx and xlsx.endswith("/results.xlsx"), f"the comparison offers a workbook: {xlsx}")
check(urllib.request.urlopen(xlsx).read()[:2] == b"PK", "the workbook downloads")

click_text("#comparison .actions button", "Faster repairs")
b.wait("return document.querySelector('#details iframe.report') !== null", 10)
time.sleep(1.5)
b.screenshot(f"{out}/10-scenario-report.png")

# --- The project list: rename, archive, undo, restore, delete. -------------------
def card(pid):
    return f"document.querySelector('[data-project={pid}]')"

b.go(url + "/")
b.wait(f"return {card('packing-line')} !== null")
b.js(f"{card('packing-line')}.querySelector('.more').click()")
b.wait(f"return {card('packing-line')}.querySelector('.menu') !== null")
b.js(f"{card('packing-line')}.querySelector('[data-action=rename]').click()")
b.wait("return document.getElementById('edit-name') !== null")
set_value("edit-name", "Packing line 2", "input")
set_value("edit-description", "Cartons packed and shipped.", "input")
b.js("document.getElementById('save-details').click()")
b.wait(f"return {card('packing-line')}?.querySelector('h2')?.textContent === 'Packing line 2'")
check("Cartons packed" in b.js(f"return {card('packing-line')}.textContent"), "description shown")
b.go(url + "/modeling?project=packing-line")
b.wait("return document.getElementById('project-name').textContent === 'Packing line 2'")
check("Renamed to Packing line 2" in b.js("return document.querySelector('.versions').textContent"), "renaming is a saved version")

b.go(url + "/")
b.wait(f"return {card('packing-line')} !== null")
b.js(f"{card('packing-line')}.querySelector('.more').click()")
b.js(f"{card('packing-line')}.querySelector('[data-action=archive]').click()")
b.wait(f"return {card('packing-line')} === null && document.querySelector('.notice')?.textContent.includes('Packing line 2 was archived')")
b.js("document.getElementById('undo').click()")
b.wait(f"return {card('packing-line')} !== null")
b.js(f"{card('packing-line')}.querySelector('.more').click()")
b.js(f"{card('packing-line')}.querySelector('[data-action=archive]').click()")
b.wait("return document.getElementById('show-archived')?.textContent.includes('(1)')")
b.js("document.getElementById('show-archived').click()")
b.wait("return document.querySelector('[data-archived=packing-line]') !== null")
b.js("document.querySelector('[data-archived=packing-line] [data-action=delete]').click()")
b.wait("return document.querySelector('[data-archived=packing-line] [data-action=confirm-delete]') !== null")
b.screenshot(f"{out}/11-archive.png")
b.js("document.querySelector('[data-archived=packing-line] [data-action=confirm-delete]').click()")
b.wait("return document.querySelector('.notice')?.textContent.includes('Packing line 2 was deleted') && document.getElementById('show-archived') === null")
check(b.js(f"return {card('packing-line')}") is None, "deleted")

# A project in another version's format is listed with the reason, not left out.
old = pathlib.Path(os.environ["DATA"]) / "projects" / "old-line"
old.mkdir()
(old / "project.yaml").write_text("format: simulancer-project/0.1\nname: Old line\nmodel: model.yaml\n")
b.go(url + "/")
b.wait("return document.querySelector('[data-unreadable=old-line]') !== null")
check("simulancer-project/0.1" in b.js("return document.querySelector('[data-unreadable=old-line]').textContent"),
      "a project this version can't open says why")
b.screenshot(f"{out}/11b-unreadable.png")
shutil.rmtree(old)

# --- New project from a template: published right away, a free address. ---------
from_fixture("bank-branch")
b.go(url + "/")
b.wait("return document.getElementById('new-project') !== null")
b.js("document.getElementById('new-project').click()")
b.wait("return document.querySelector('[data-from=\"template:bank-branch\"]') !== null")
b.js("document.querySelector('[data-from=\"template:bank-branch\"]').click()")
b.wait("return document.getElementById('new-name').placeholder === 'Bank branch'")
# The Create button names the choice and stays in the window over the long gallery (#352).
check(b.js("return document.getElementById('create-project').textContent") == "Create from Bank branch",
      "the Create button names the template")
for y in ["0", "document.documentElement.scrollHeight / 2"]:
    b.js(f"window.scrollTo(0, {y})")
    check(b.js("const r = document.getElementById('create-project').getBoundingClientRect();"
               " return document.documentElement.scrollHeight > window.innerHeight + 200"
               " && r.top >= 0 && r.bottom <= window.innerHeight"),
          f"Create in the window over a gallery taller than it (scrolled to {y})")
b.js("document.querySelector('[data-from=\"\"]').click()")
check(b.js("return document.getElementById('create-project').textContent") == "Create a blank project", "blank named")
b.js("document.querySelector('[data-from=\"template:bank-branch\"]').click()")
b.js("document.getElementById('create-project').click()")
b.wait("return location.search === '?project=bank-branch-2' && document.querySelector('.diagram > svg') !== null", 10)
check("published v1" in b.js("return document.querySelector('.versions').textContent"), "templates start published")
b.go(url + "/simulation?project=bank-branch-2")
b.wait("return document.querySelector('dl.decisions')?.textContent.includes('Tellers on duty')")
b.screenshot(f"{out}/12-bank-simulation.png")
for template in ["assembly-line", "warehouse"]:
    from_template(template)
b.go(url + "/modeling?project=assembly-line")
b.wait(f"return {obj('pack')} !== null", 10)
click_obj("pack")
b.wait("return document.getElementById('f-servers-pack-changeover')?.value === '1.5 min'")
# Taking a resource no server gives back is an error at that field.
click_obj("frame")
b.wait("return document.querySelector('[data-take=technician]') !== null")
b.js("const i = document.querySelector('[data-take=technician]'); i.value = '1'; i.dispatchEvent(new Event('change'))")
b.wait("return [...document.querySelectorAll('.field.error .message')].some(m => m.textContent.includes('still carrying it'))", 10)
b.js("document.querySelector('[data-take=technician]').closest('.field').querySelector('.reset').click()")
b.wait("return document.getElementById('pending')?.textContent === 'all changes saved'", 10)
for template in ["assembly-line", "bank-branch", "warehouse"]:
    b.go(url + f"/modeling?project={template}")
    b.wait("return document.querySelector('.diagram > svg') !== null && document.querySelector('.versions') !== null", 10)
    b.screenshot(f"{out}/13-{template}.png")
check(b.js("return document.getElementById('f-throughput-per').value") == "operations", "throughput per working hour of the warehouse's operations")
check(b.js("return document.querySelector('.panel h3').textContent") == "Experiment", "the page opens on the experiment")
click_obj("trucks")
b.wait("return document.querySelector('.panel h3')?.textContent === 'trucks'")
b.js("document.querySelector('.diagram > svg').dispatchEvent(new MouseEvent('click', {bubbles: true}))")
time.sleep(0.3)
check(b.js("return document.querySelector('.panel h3').textContent") == "trucks", "clicking empty space keeps what's open")
click_obj("trucks")
b.wait("return document.getElementById('f-arrivals-mode')?.value === 'restock'")
check(b.js("return document.getElementById('f-sources-trucks-reorder_point').value") == "250", "reorder point")
click_obj("pick")
b.wait("return document.getElementById('f-keeps-clock')?.value === 'order'")
# Forklifts carry pallets along a transport.
b.js("document.querySelector('[data-connection=to_racks]').dispatchEvent(new MouseEvent('click', {bubbles: true}))")
b.wait("return document.querySelector('.panel .kind')?.textContent === 'Transport'")
check(b.js("return document.getElementById('f-transports-to_racks-by').value") == "forklifts", "carried by forklifts")
check("to_racks · forklifts, 60 m" in b.js("return document.querySelector('.diagram > svg').textContent"), "transport on the diagram")
# Its road can bend (#323): a point to drag appears, and straight again takes it away.
b.js("document.getElementById('f-road-bend').click()")
b.wait("return document.querySelector('.diagram .bend[data-bend=\"0\"]') !== null && document.getElementById('f-road-straight') !== null", 10)
check(b.js("return document.querySelector('[data-connection=to_racks]').getAttribute('points').split(' ').length") == 3, "the road goes through its bend")
b.js("document.getElementById('f-road-straight').click()")
b.wait("return document.querySelector('.diagram .bend') === null && document.getElementById('f-road-straight') === null", 10)
for _ in range(2):
    b.js("document.getElementById('undo').click()")
b.wait("return document.querySelector('.diagram .bend') === null", 10)
# The three forklifts are parked at their home on the diagram; clicking them
# opens the Vehicles definition, where their look is chosen (a layout change).
parked = "return [document.querySelector('[data-vehicles=forklifts]')?.dataset.model, document.querySelectorAll('[data-vehicles=forklifts] > g.art').length]"
check(b.js(parked) == ["forklift", 3], f"forklifts parked on the diagram: {b.js(parked)}")
b.js("document.querySelector('[data-vehicles=forklifts]').dispatchEvent(new MouseEvent('click', {bubbles: true}))")
b.wait("return document.querySelector('[data-fleet-look=forklifts]') !== null")
check(b.js("return [...document.querySelector('[data-fleet-look=forklifts]').options].map(o => o.value)") == ["forklift", "agv", "pallet_jack", "tugger", "truck", "car"], "vehicle looks")
check(b.js("return document.querySelector('[data-fleet-look=forklifts]').value") == "forklift", "the warehouse's forklifts")
b.js("const s = document.querySelector('[data-fleet-look=forklifts]'); s.value = 'tugger'; s.dispatchEvent(new Event('change'))")
b.wait("return document.querySelector('[data-fleet-look=forklifts]')?.value === 'tugger' && document.getElementById('undo').disabled === false")
check(b.js(parked) == ["tugger", 3], "the diagram follows the look")
b.js("document.getElementById('undo').click()")
b.wait("return document.querySelector('[data-fleet-look=forklifts]')?.value === 'forklift'")
# Several pallets a trip: the Load section, and how long to wait once there's room (issue #185).
section = lambda id: f"document.querySelector('#properties details[data-section={id}]')"
check(b.js(f"return {section('load')}.open") is False, "Load starts closed: one part a trip")
check(b.js("return document.getElementById('f-vehicles-forklifts-max_wait') === null"), "no waiting with one pallet a trip")
b.js(f"{section('load')}.open = true")
set_value("f-vehicles-forklifts-carries", "4")
b.wait("return document.getElementById('f-vehicles-forklifts-max_wait') !== null", 10)
set_value("f-vehicles-forklifts-max_wait", "5 min")
b.wait(f"return {section('load')}.querySelector('summary').textContent === 'Load · 4 parts a trip'", 10)
b.wait("return document.querySelector('.field.error') === null && !document.querySelector('.status:not(.ok)')", 10)
check(b.js(f"return {section('availability')} !== null"), "an Availability section for shifts and failures")
b.js(f"{section('availability')}.open = true")
b.js("[...document.querySelectorAll('#properties button')].find(x => x.textContent === 'Add a failure').click()")
b.wait("return document.getElementById('f-vehicles-forklifts-failures-0-counts') !== null", 10)
check(b.js("return [...document.getElementById('f-vehicles-forklifts-failures-0-counts').options].map(o => o.value)") == ["busy_time", "clock_time"], "vehicles' failures count time")
b.wait("return document.querySelector('.field.error') === null && !document.querySelector('.status:not(.ok)')", 10)
# Breaks taken in turn, one forklift after the other (#315).
check(b.js(f"return {section('breaks')}.open") is False, "Breaks starts closed")
b.js(f"{section('breaks')}.open = true")
b.js("document.getElementById('f-vehicle-breaks-forklifts').click()")
b.wait("return document.getElementById('f-vehicle-breaks-forklifts-at')?.value === '12:00'", 10)
set_value("f-vehicle-breaks-forklifts-at", "10:00, 15:00")
b.wait(f"return {section('breaks')}.querySelector('summary').textContent === 'Breaks · 30 min at 10:00, 15:00'", 10)
b.wait("return document.querySelector('.field.error') === null && !document.querySelector('.status:not(.ok)')", 10)
b.js("document.getElementById('f-vehicles-forklifts-home').scrollIntoView({block: 'start'})")
time.sleep(0.2)
b.screenshot(f"{out}/32-vehicle-load.png")
for _ in range(5):
    b.js("document.getElementById('undo').click()")
b.wait("return document.getElementById('f-vehicles-forklifts-max_wait') === null", 10)
# A second fleet can share the transport (#315): ticked, listed, renamed and removed with it.
b.js("document.getElementById('add-vehicles').click()")
b.wait("return document.querySelectorAll('#vehicles [data-fleet]').length === 2", 10)
rename = "const i = [...document.querySelectorAll('#vehicles [data-fleet]')].at(-1); i.value = 'trucks_b'; i.dispatchEvent(new Event('change'))"
b.js("document.querySelector('[data-connection=to_racks]').dispatchEvent(new MouseEvent('click', {bubbles: true}))")
b.wait("return document.querySelectorAll('[data-carried-by]').length === 2", 10)
check(b.js("return [...document.querySelectorAll('[data-carried-by]')].map(i => [i.checked, i.disabled])") == [[True, True], [False, False]], "one fleet always carries it")
b.js("[...document.querySelectorAll('[data-carried-by]')].at(-1).click()")
b.wait("return document.querySelector('.diagram > svg').textContent.includes('to_racks · forklifts or ')", 10)
b.wait("return document.querySelector('.field.error') === null && !document.querySelector('.status:not(.ok)')", 10)
b.js("document.querySelector('[data-vehicles=forklifts]').dispatchEvent(new MouseEvent('click', {bubbles: true}))")
b.wait("return document.querySelectorAll('#vehicles [data-fleet]').length === 2", 10)
b.js(rename)
b.wait("return document.querySelector('.diagram > svg').textContent.includes('to_racks · forklifts or trucks_b, 60 m')", 10)
b.js("[...document.querySelectorAll('#vehicles button')].find(x => x.title === 'Remove trucks_b').click()")
b.wait("return document.querySelector('.diagram > svg').textContent.includes('to_racks · forklifts, 60 m')", 10)
for _ in range(4):
    b.js("document.getElementById('undo').click()")
b.wait("return document.querySelectorAll('[data-vehicles]').length === 1", 10)
click_obj("break_pallet")
b.wait("return document.getElementById('f-split-type')?.value === 'carton' && document.getElementById('f-split-count').value === '10'")
# Into another type too: one group (#321); the second may be none.
b.js("document.getElementById('f-split-add').click()")
b.wait("return document.getElementById('f-split-type-1') !== null && document.getElementById('f-split-count-1').value === '1'", 10)
b.js("const i = document.getElementById('f-split-count-1'); i.value = '0'; i.dispatchEvent(new Event('change'))")
b.wait("return document.getElementById('f-split-count-1')?.value === '0' && document.querySelector('.field.error') === null && !document.querySelector('.status:not(.ok)')", 10)
b.js("[...document.querySelectorAll('#properties button')].find(x => x.title.startsWith('Not into')).click()")
b.wait("return document.getElementById('f-split-type-1') === null", 10)
for _ in range(3):
    b.js("document.getElementById('undo').click()")
b.wait("return document.getElementById('f-split-add') !== null && document.getElementById('f-split-type-1') === null", 10)
# Picking up from a queue (#223): offered where a server has two ways in,
# and taken out of its inputs.
click_obj("pick")
b.wait(f"return {section('flow')} !== null", 10)
b.js(f"{section('flow')}.open = true")
b.wait("return document.getElementById('f-picks-up') !== null", 10)
check(b.js("return [...document.getElementById('f-picks-up').options].map(o => o.value)") == ["", "shelves", "backlog"], "the queues pick can pick up from")
set_value("f-picks-up", "backlog")
b.wait(f"return document.getElementById('f-picks-up-to') !== null && {section('flow')}.querySelector('summary').textContent.includes('picks up from backlog')", 10)
set_value("f-picks-up-to", "4")
b.wait("return document.getElementById('f-picks-up-to')?.value === '4'", 10)
for _ in range(2):
    b.js("document.getElementById('undo').click()")
b.wait("return document.getElementById('f-picks-up')?.value === '' && document.getElementById('f-picks-up-to') === null", 10)

# --- Queues: a capacity, no length; dragging redraws them without changing the model.
b.go(url + "/modeling?project=bank-branch")
b.wait("return document.querySelector('[data-connection=teller_line]') !== null", 10)
# A server with capacity 5 is five counters, without "×5" in its name.
units = "return document.querySelector('[data-object=%s]').parentNode.querySelectorAll(':scope > g.art > g.art').length"
check(b.js(units % "tellers") == 5 and b.js(units % "advisors") == 3, "servers drawn as their units")
check(b.js("return [...document.querySelectorAll('.diagram > svg text')].map(t => t.textContent).filter(t => t.startsWith('tellers'))") == ["tellers"], "no ×N where units are drawn")
# Tellers and advisors are drawn as clerks where they wait; clicking them opens
# Resources, where "Not drawn" takes them off (a layout change, undoable).
crew = "return [...document.querySelectorAll('[data-crew]')].map(g => [g.dataset.crew, g.dataset.model, g.querySelectorAll(':scope > g.art').length])"
check(b.js(crew) == [["teller", "clerk", 3], ["advisor", "clerk", 2]], f"resources drawn where they wait: {b.js(crew)}")
b.js("document.querySelector('[data-crew=teller]').dispatchEvent(new MouseEvent('click', {bubbles: true}))")
b.wait("return document.querySelector('[data-crew-look=teller]') !== null")
check(b.js("return [...document.querySelector('[data-crew-look=teller]').options].map(o => o.value)") == ["", "worker", "clerk"], "resource looks")
b.js("const s = document.querySelector('[data-crew-look=teller]'); s.value = ''; s.dispatchEvent(new Event('change'))")
b.wait("return document.querySelector('[data-crew=teller]') === null && document.getElementById('undo').disabled === false")
b.js("document.getElementById('undo').click()")
b.wait("return document.querySelector('[data-crew=teller]') !== null && document.querySelector('[data-crew-look=teller]')?.value === 'clerk'")
# The bank's model calls what flows "customers".
define("part-types")
b.wait("return document.getElementById('part-types') !== null")
check(b.js("return document.getElementById('define-part-types').textContent").startswith("Customer types"), "the model's words in definitions")
check(b.js("return document.querySelector('#part-types .group-title').textContent") == "Customer types", "the model's words")
check(b.js("return document.getElementById('add-source').title") == "Where customers come from", "the model's words in tooltips")
# Customers are drawn as people, a layout change chosen with the type.
check(b.js("return [...document.querySelectorAll('[data-type-look]')].map(s => s.value)") == ["person", "person", "person"], "customers drawn as people")
check(b.js("return [...document.querySelector('[data-type-look=quick]').options].map(o => o.value)") == ["box", "pallet", "person", "car"], "part looks")
b.js("const s = document.querySelector('[data-type-look=quick]'); s.value = 'box'; s.dispatchEvent(new Event('change'))")
b.wait("return document.querySelector('[data-type-look=quick]')?.value === 'box' && document.getElementById('undo').disabled === false")
b.js("document.getElementById('undo').click()")
b.wait("return document.querySelector('[data-type-look=quick]')?.value === 'person'")
# The staff finish serving after closing.
define("schedules")
b.wait("return document.querySelector('[data-finish=staff_hours]') !== null")
check(b.js("return document.querySelector('[data-finish=staff_hours]').checked") is True, "finish work")
# Customers arrive by time of day: the door's panel shows the periods.
click_obj("door")
b.wait("return document.getElementById('f-arrivals-mode')?.value === 'profile'")
check(b.js("return document.querySelectorAll('#profile [data-period]').length") == 3, "three periods")
check("About 310 customers a day" in b.js("return document.getElementById('profile').textContent"), "customers a day")
# Tellers on duty by time of day: the same periods control, offered under the number.
define("resources")
b.wait("return document.getElementById('f-resources-teller-capacity-by-time') !== null")
check(b.js("return document.getElementById('f-resources-teller-capacity').value") == "3", "one number at first")
b.js("document.getElementById('f-resources-teller-capacity-by-time').click()")
periods = "#f-resources-teller-capacity-periods"
b.wait(f"return document.querySelectorAll('{periods} [data-period]').length === 2")
check(b.js(f"return [...document.querySelectorAll('{periods} [data-value]')].map(i => i.value)") == ["3", "3"], "each period starts at the number")
b.js(f"const i = document.querySelector('{periods} [data-value=\"1\"]'); i.value = '5'; i.dispatchEvent(new Event('change'))")
b.wait(f"return document.querySelector('{periods} [data-value=\"1\"]')?.value === '5'")
check(b.js("return document.querySelector('[data-expose=\"resources.teller.capacity.12:00-17:00\"]') !== null"), "a period's capacity can be a decision")
b.wait("return document.querySelector('.field.error') === null && !document.querySelector('.status:not(.ok)')", 10)
b.screenshot(f"{out}/13b-capacity-by-time.png")
b.js("document.getElementById('f-resources-teller-capacity-all-day').click()")
b.wait("return document.getElementById('f-resources-teller-capacity')?.value === '5'")
for _ in range(3):
    b.js("document.getElementById('undo').click()")
b.wait("return document.getElementById('f-resources-teller-capacity')?.value === '3' && document.getElementById('undo').disabled", 10)
click_obj("door")
b.wait("return document.getElementById('f-arrivals-mode')?.value === 'profile'")
b.js("document.querySelector('[data-connection=teller_line]').dispatchEvent(new MouseEvent('click', {bubbles: true}))")
b.wait("return document.querySelector('.panel .kind')?.textContent === 'Queue'")
check(b.js("return document.getElementById('f-capacity').value") == "15", "queue capacity shown")
check(b.js("return document.getElementById('f-queues-teller_line-patience').value") == "exponential(20 min)", "patience shown")
check("teller_line · 15" in b.js("return document.querySelector('.diagram > svg').textContent"), "capacity on the diagram")
b.js(f"""
  const r = {obj('tellers')}, box = r.getBoundingClientRect(), px = document.querySelector('.diagram > svg').getScreenCTM().a;
  const at = (dx) => ({{ clientX: box.x + box.width / 2 + dx, clientY: box.y + box.height / 2, bubbles: true, button: 0 }});
  r.dispatchEvent(new PointerEvent('pointerdown', at(0)));
  window.dispatchEvent(new PointerEvent('pointermove', at(3 * px)));
  window.dispatchEvent(new PointerEvent('pointerup', at(3 * px)));
""")
# Only the layout changed: no model change (the queue has no length to follow the drawing).
b.wait("return document.getElementById('pending')?.textContent === 'unsaved layout'", 10)
b.js("document.querySelector('[data-connection=teller_line]').dispatchEvent(new MouseEvent('click', {bubbles: true}))")
b.wait("return document.getElementById('f-capacity') !== null")
set_value("f-capacity", "")
b.wait("return document.querySelector('.diagram > svg').textContent.includes('teller_line · ∞')", 10)
b.screenshot(f"{out}/14-queues.png")

# --- Documentation: a page of its own (#169), read by everyone, edited by engineers.
b.go(url + "/modeling?project=bank-branch")
b.wait("return document.getElementById('to-documentation')?.href.endsWith('documentation?project=bank-branch')", 10)
check(b.js("return document.getElementById('tab-documentation')") is None, "no Documentation tab on the Modeling page")
b.js("document.getElementById('to-documentation').click()")
b.wait("return document.querySelector('#doc-view h1')?.textContent === 'Bank branch'", 10)
check(b.js("return document.getElementById('doc-version').value") == "v1", "it opens on the published version")
check(b.js("return document.getElementById('doc-edit')") is None, "a published version isn't edited")
b.js("document.getElementById('doc-to-working').click()")
b.wait("return document.getElementById('doc-edit') !== null", 10)
b.js("document.getElementById('doc-edit').click()")
b.wait("return document.activeElement?.id === 'doc-text'")
set_value("doc-text", "# Bank branch\n\n## Business rules\n\n- Advisors see **booked** customers first. <script>bad()</script>\n", "input")
b.wait("return document.querySelector('#doc-preview strong')?.textContent === 'booked'", 10)
check(b.js("return document.querySelector('#doc-preview script')") is None, "HTML in the documentation is text")
check(b.js("return document.activeElement.id") == "doc-text", "typing keeps the focus")
check(b.js("return document.getElementById('doc-save').disabled") is False, "a change can be saved")
check(leaving_asks(), "leaving with unsaved documentation asks first")
b.screenshot(f"{out}/15-documentation.png")
set_value("doc-message", "Explained the advisors", "input")
b.js("document.getElementById('doc-save').click()")
b.wait("return document.querySelector('.status.ok')?.textContent.startsWith('Saved: Explained the advisors')", 10)
check(b.js("return document.querySelector('#doc-view h2').textContent") == "Business rules", "saved documentation shown")
check(b.js("return document.getElementById('doc-version').value") == "working", "on the working copy, until it's published")
check(not leaving_asks(), "nothing to ask once saved")

# --- Pages (#177): a new page, links between pages, several pages in one version, rename, delete.
check(b.js("return [...document.querySelectorAll('.doc-pages button')].map(x => x.textContent)") == ["Home"], "one page: Home")
b.js("document.getElementById('doc-new').click()")
set_value("doc-new-title", "Advisor rules", "input")
b.js("document.getElementById('doc-create').click()")
b.wait("return document.activeElement?.id === 'doc-text' && location.search.includes('page=advisor-rules')", 10)
set_value("doc-text", "# Advisor rules\n\nBack [home](../README.md). See [queues](queues.md).\n", "input")
b.wait("return document.querySelector('#doc-preview a.broken')?.textContent === 'queues'", 10)
check(b.js("return document.querySelector('#doc-preview a:not(.broken)').getAttribute('href')") == "documentation?project=bank-branch&version=working",
      "a link to the home page stays on the page")
b.js("document.querySelector('.doc-pages button[data-page=\"\"]').click()")
b.wait("return document.getElementById('doc-text')?.value.startsWith('# Bank branch')")
set_value("doc-text", b.js("return document.getElementById('doc-text').value") + "\nSee [the advisors' rules](docs/advisor-rules.md).\n", "input")
b.wait("return document.getElementById('doc-changed').textContent.startsWith('2 pages changed')", 10)
check(b.js("return document.getElementById('doc-version').disabled"), "no other version while pages are being edited")
check(leaving_asks(), "leaving with unsaved pages asks first")
set_value("doc-message", "Wrote the advisors' rules", "input")
b.js("document.getElementById('doc-save').click()")
b.wait("return document.querySelector('.status.ok')?.textContent.startsWith(\"Saved: Wrote the advisors' rules\")", 10)
check(b.js("return [...document.querySelectorAll('.doc-pages button')].map(x => x.textContent)") == ["Home", "Advisor rules"], "the new page is listed")
b.js("[...document.querySelectorAll('#doc-view a')].find(a => a.textContent === \"the advisors' rules\").click()")
b.wait("return document.querySelector('#doc-view h1')?.textContent === 'Advisor rules' && location.search.includes('page=advisor-rules')", 10)
b.screenshot(f"{out}/15b-documentation-pages.png")
set_value("doc-search", "booked", "input")
check(b.js("return [...document.querySelectorAll('.doc-pages button')].map(x => x.dataset.page)") == [""], "the search finds the page that says it")
set_value("doc-search", "", "input")
b.js("document.getElementById('doc-rename').click()")
set_value("doc-rename-title", "Advisor priority", "input")
b.js("document.getElementById('doc-rename-save').click()")
b.wait("return location.search.includes('page=advisor-priority') && document.querySelector('#doc-view h1')?.textContent === 'Advisor priority'", 10)
b.js("document.querySelector('.doc-pages button[data-page=\"\"]').click()")
b.wait("return [...document.querySelectorAll('#doc-view a')].some(a => a.href.endsWith('page=advisor-priority'))", 10)
check(True, "renaming a page fixes the links to it")
b.js("document.querySelector('.doc-pages button[data-page=\"advisor-priority\"]').click()")
b.wait("return document.getElementById('doc-delete') !== null")
b.js("window.confirm = () => true; document.getElementById('doc-delete').click()")
b.wait("return document.querySelector('.status.ok')?.textContent.startsWith('Saved: Deleted the page') && document.querySelectorAll('.doc-pages button').length === 1", 10)
check(b.js("return document.querySelector('#doc-view a.broken')?.textContent") == "the advisors' rules", "a link to a deleted page shows as broken")

# --- Someone else saves the page while it's being edited: nothing of anyone's is lost.
def save_elsewhere(pages):
    """Another tab's save, on top of whatever's there."""
    status = b.js("return fetch('api/v1/projects/bank-branch/save', {method: 'POST', headers: {'content-type': 'application/json'}, body: arguments[0]}).then(r => r.status)"
                  .replace("arguments[0]", json.dumps(json.dumps({"pages": pages, "message": "Elsewhere"}))))
    check(status == 200, f"another tab saves: {status}")


original = b.js("return fetch('api/v1/projects/bank-branch').then(r => r.json()).then(d => d.pages[0].text)")
save_elsewhere({"": original + "\nWritten elsewhere, before.\n"})
b.js("document.getElementById('doc-edit').click()")
b.wait("return document.getElementById('doc-text')?.value.includes('Written elsewhere, before.')", 10)
set_value("doc-text", original + "\nWritten here.\n", "input")
save_elsewhere({"": original + "\nWritten elsewhere, meanwhile.\n"})
b.js("document.getElementById('doc-save').click()")
b.wait("return document.getElementById('doc-conflict') !== null", 10)
check("Written here." in b.js("return document.getElementById('doc-text').value"), "what was written stays in the editor")
check("Written elsewhere, meanwhile." in b.js("return document.getElementById('doc-theirs').value"), "beside what was saved meanwhile")
saved = "return fetch('api/v1/projects/bank-branch').then(r => r.json()).then(d => d.pages[0].text)"
check("Written elsewhere, meanwhile." in b.js(saved), "which wasn't replaced")
b.screenshot(f"{out}/15f-documentation-conflict.png")
set_value("doc-text", original + "\nWritten here and elsewhere.\n", "input")
b.js("document.getElementById('doc-save').click()")
b.wait("return document.querySelector('.status.ok')?.textContent.startsWith('Saved:') && document.getElementById('doc-conflict') === null", 10)
check("Written here and elsewhere." in b.js(saved), "saving again, having seen it, goes through")
b.js("document.getElementById('doc-edit').click()")
b.wait("return document.getElementById('doc-text') !== null", 10)
set_value("doc-text", "# Mine\n", "input")
save_elsewhere({"": original})
b.js("document.getElementById('doc-save').click()")
b.wait("return document.getElementById('doc-use-saved') !== null", 10)
b.js("document.getElementById('doc-use-saved').click()")
b.wait("return document.getElementById('doc-conflict') === null")
check(b.js("return document.getElementById('doc-text').value") == original and not leaving_asks(), "or theirs is kept")
b.js("document.getElementById('doc-cancel').click()")
b.wait("return document.getElementById('doc-edit') !== null")

# --- Links to the model (#178): from a page to Modeling, "Documented in", and renames carried.
b.js("document.getElementById('doc-edit').click()")
b.wait("return document.getElementById('doc-link-model') !== null")
text = b.js("return document.getElementById('doc-text').value")
set_value("doc-text", text + "\n## Opening hours\n\nThe [doors](model:schedules.doors_open) open at 9, the [old kiosk](model:servers.old_kiosk) is gone.\n", "input")
b.js("const t = document.getElementById('doc-text'); t.setSelectionRange(t.value.length, t.value.length)")
b.js("const s = document.getElementById('doc-link-model'); s.value = 'servers.kiosk'; s.dispatchEvent(new Event('change'))")
check(b.js("return document.getElementById('doc-text').value.endsWith('[kiosk](model:servers.kiosk)')"), "the picker writes a link to the model")
b.wait("return document.querySelector('#doc-preview a[href*=\"select=servers.kiosk\"]') !== null", 10)
set_value("doc-message", "Linked the doors", "input")
b.js("document.getElementById('doc-save').click()")
b.wait("return document.querySelector('.status.ok')?.textContent.startsWith('Saved: Linked the doors')", 10)
check(b.js("return document.querySelector('#doc-view a.model-ref.broken')?.textContent") == "old kiosk", "a link to what the model doesn't have shows as broken")
b.screenshot(f"{out}/15c-documentation-model-links.png")
b.js("[...document.querySelectorAll('#doc-view a.model-ref')].find(a => a.textContent === 'doors').click()")
b.wait("return document.querySelector('#properties h3')?.textContent === 'Schedules' && document.getElementById('documented-in') !== null", 10)
check(b.js("return location.search") == "?project=bank-branch", "the selection isn't kept in the address")
check(b.js("return document.querySelector('#documented-in li').textContent") == "doors_open: Home › Opening hours", "Documented in: the page and its section")
check(b.js("return document.querySelector('#documented-in a').getAttribute('href')").endswith("#opening-hours"), "it links to the section")
b.screenshot(f"{out}/15d-documented-in.png")
b.js("const i = document.querySelector('[data-schedule=doors_open]'); i.value = 'branch_open'; i.dispatchEvent(new Event('change'))")
b.wait("return document.querySelector('[data-schedule=branch_open]') !== null")
check(leaving_asks(), "the documentation's rename is unsaved with the model's")
# Meanwhile, someone writes on that page: the link is changed in what they wrote.
save_elsewhere({"": b.js(saved) + "\nHolidays are closed.\n"})
set_value("save-message", "Renamed the doors' schedule", "input")
b.js("document.getElementById('save').click()")
b.wait("return document.querySelector('.status.ok')?.textContent.startsWith(\"Saved: Renamed the doors' schedule\")", 10)
b.wait("return document.querySelector('#documented-in li')?.textContent === 'branch_open: Home › Opening hours'", 10)
b.go(url + "/documentation?project=bank-branch&version=working")
b.wait("return document.querySelector('#doc-view a.model-ref[href*=\"select=schedules.branch_open\"]') !== null", 10)
check("Holidays are closed." in b.js("return document.getElementById('doc-view').textContent"), "renaming in Modeling changes the documentation's links, and keeps what was written meanwhile")

# --- Images (#179): added from the editor, shown, and offered for removal once no page shows them.
b.js("document.getElementById('doc-edit').click()")
b.wait("return document.getElementById('doc-image') !== null")
b.js("const t = document.getElementById('doc-text'); t.setSelectionRange(t.value.length, t.value.length)")
b.js("""
  const c = document.createElement('canvas'); c.width = 40; c.height = 30;
  const g = c.getContext('2d'); g.fillStyle = '#c33'; g.fillRect(0, 0, 40, 30);
  const bytes = Uint8Array.from(atob(c.toDataURL('image/png').split(',')[1]), ch => ch.charCodeAt(0));
  const dt = new DataTransfer(); dt.items.add(new File([bytes], 'Front door.png', { type: 'image/png' }));
  const input = document.getElementById('doc-image'); input.files = dt.files; input.dispatchEvent(new Event('change'));
""")
b.wait("return document.getElementById('doc-text')?.value.includes('![Front door](docs/images/front-door.png)')", 10)
b.wait("const i = document.querySelector('#doc-preview img'); return i !== null && i.complete && i.naturalWidth === 40", 10)
check(b.js("return document.querySelector('.status.ok')?.textContent.startsWith('Saved: Added docs/images/front-door.png')"), "the image is a version of its own")
set_value("doc-message", "Showed the front door", "input")
b.js("document.getElementById('doc-save').click()")
b.wait("const i = document.querySelector('#doc-view img'); return i !== null && i.complete && i.naturalWidth === 40 && i.alt === 'Front door'", 10)
check(b.js("return document.getElementById('unused-images')") is None, "a shown image isn't offered for removal")
b.screenshot(f"{out}/15e-documentation-image.png")
b.js("document.getElementById('doc-edit').click()")
b.wait("return document.getElementById('doc-text') !== null", 10)
set_value("doc-text", b.js("return document.getElementById('doc-text').value").replace("![Front door](docs/images/front-door.png)\n", ""), "input")
b.wait("return document.querySelector('#unused-images [data-image=\"front-door.png\"]') !== null", 10)
b.js("document.getElementById('doc-save').click()")
b.wait("return document.querySelector('.status.ok')?.textContent.startsWith('Saved:') && document.getElementById('doc-edit') !== null", 10)
b.js("window.confirm = () => true; document.querySelector('#unused-images [data-image=\"front-door.png\"]').click()")
b.wait("return document.querySelector('.status.ok')?.textContent.startsWith('Saved: Removed docs/images/front-door.png') && document.getElementById('unused-images') === null", 10)
check(True, "an image no page shows can be removed")
b.go(url + "/modeling?project=bank-branch")
b.wait("return document.querySelector('.diagram > svg') !== null", 10)
versions = b.js("return document.querySelector('.versions').textContent")
check("Linked the doors" in versions and "Showed the front door" in versions, "versions of their own")

# --- Side panels: each icon opens its panel, and clicking it again closes it.
b.js("document.getElementById('show-runs').click()")
check(b.js("return !document.getElementById('side').hidden && !document.getElementById('side-runs').hidden"), "recent runs open")
check(b.js("return document.getElementById('side-components').hidden"), "one panel at a time")
b.js("document.getElementById('show-runs').click()")
check(b.js("return document.getElementById('side').hidden"), "clicking the open panel's icon closes it")
b.js("document.getElementById('show-components').click()")
check(b.js("return !document.getElementById('side-components').hidden"), "components open")
# --- Attributes: declared in the model settings, set with formulas checked as you type.
b.go(url + "/modeling?project=bank-branch")
define("attributes")
b.wait("return document.getElementById('add-attribute') !== null", 10)
b.js("document.getElementById('add-attribute').click()")
b.wait("return document.querySelector('[data-attribute=attribute_1]') !== null")
time.sleep(1)  # the check runs after a pause; the bank has no attributes yet
check(b.js("return document.querySelector('#attributes .field.error') === null"), "first attribute added without errors")
b.js("const i = document.querySelector('[data-attribute=attribute_1]'); i.value = 'due'; i.dispatchEvent(new Event('change'))")
b.wait("return document.getElementById('f-attributes-due-default') !== null")
set_value("f-attributes-due-default", "0 s")
click_obj("door")
b.wait("return document.getElementById('add-set') !== null")
b.js("document.getElementById('add-set').click()")
b.wait("return document.querySelector('[data-set=due]') !== null")
b.js("const i = document.querySelector('[data-set=due]'); i.value = 'now + 4'; i.dispatchEvent(new Event('change'))")
b.wait("return document.querySelector('#sets .message')?.textContent.includes(\"can't add a time and a plain number\")", 10)
b.js("const i = document.querySelector('[data-set=due]'); i.value = 'now + 4 h'; i.dispatchEvent(new Event('change'))")
b.wait("return document.querySelector('#sets') !== null && document.querySelector('#sets .message') === null && document.getElementById('save') && !document.getElementById('save').disabled", 10)
b.screenshot(f"{out}/16-attributes.png")
set_value("save-message", "Due dates", "input")
b.js("document.getElementById('save').click()")
b.wait("return document.getElementById('pending')?.textContent === 'all changes saved'", 10)
model = json.load(urllib.request.urlopen(url + "/api/v1/projects/bank-branch"))["tree"]
check(model["attributes"] == {"due": {"default": "0 s"}}, f"attribute saved: {model.get('attributes')}")
check(model["sources"]["door"]["sets"] == {"due": "now + 4 h"}, f"sets saved: {model['sources']['door'].get('sets')}")
# The teller line serves the earliest due date first.
b.js("document.querySelector('[data-connection=teller_line]').dispatchEvent(new MouseEvent('click', {bubbles: true}))")
b.wait("return document.getElementById('f-queue-order') !== null")
check("Lowest due first" in b.js("return [...document.querySelectorAll('#f-queue-order option')].map(o => o.textContent)"), "attributes as queue orders")
set_value("f-queue-order", "lowest:due")
b.wait("return document.getElementById('pending')?.textContent === '1 unsaved change'", 10)
set_value("save-message", "Earliest due first", "input")
b.js("document.getElementById('save').click()")
b.wait("return document.getElementById('pending')?.textContent === 'all changes saved'", 10)
model = json.load(urllib.request.urlopen(url + "/api/v1/projects/bank-branch"))["tree"]
check(model["queues"]["teller_line"]["order"] == {"lowest": "due"}, f"order saved: {model['queues']['teller_line'].get('order')}")
# The kiosk sends customers by condition; a typo in a condition is shown on its route.
click_obj("kiosk")
b.wait("return document.getElementById('f-servers.kiosk.output-rule') !== null")
# The shortest line among the ways a part may take (#311).
set_value("f-servers.kiosk.output-rule", "shortest_queue")
b.wait("return document.getElementById('f-servers.kiosk.output-count') !== null && document.querySelectorAll('[data-open-when]').length >= 2", 10)
b.js("const i = document.querySelector('[data-open-when]'); i.value = 'due < now'; i.dispatchEvent(new Event('change'))")
set_value("f-servers.kiosk.output-count", "with_server")
b.wait("return document.getElementById('f-servers.kiosk.output-count')?.value === 'with_server' && document.querySelector('[data-open-when]')?.value === 'due < now' && document.querySelector('.field.error') === null", 10)
b.js("const i = document.querySelector('[data-open-when]'); i.value = 'uniform(0, 1) < 0.5'; i.dispatchEvent(new Event('change'))")
b.wait("return document.querySelector('.field.error .message')?.textContent.includes(\"can't draw\")", 10)
set_value("f-servers.kiosk.output-rule", "by_condition")
b.wait("return document.querySelector('[data-when=\"0\"]') !== null")
b.js("const i = document.querySelector('[data-when=\"0\"]'); i.value = 'due < nwo'; i.dispatchEvent(new Event('change'))")
b.wait("return document.querySelector('.route .message')?.textContent.includes(\"`nwo` in `due < nwo` isn't an attribute\")", 10)
b.js("const i = document.querySelector('[data-when=\"0\"]'); i.value = 'due < now'; i.dispatchEvent(new Event('change'))")
b.wait("return document.querySelector('[data-when]') !== null && document.querySelector('.route .message') === null", 10)
b.screenshot(f"{out}/17-routes-by-condition.png")
set_value("save-message", "Kiosk by due date", "input")
b.js("document.getElementById('save').click()")
b.wait("return document.getElementById('pending')?.textContent === 'all changes saved'", 10)

# --- Measures: results of the model's own, a definition edited on the right.
define("measures")
b.wait("return document.getElementById('add-measure') !== null", 10)
check(b.js("return document.getElementById('define-measures').textContent") == "Measuresnone yet", "no measures yet")
b.js("document.getElementById('add-measure').click()")
b.wait("return document.querySelector('[data-measure=lead_time]') !== null")
check(b.js("return document.getElementById('f-measures-lead_time-from').value") == "door", "from the first source")
check(b.js("return document.getElementById('f-measures-lead_time-to').value") == "exit", "to the first sink")
check("exit" not in b.js("return [...document.querySelectorAll('#f-measures-lead_time-from option')].map(o => o.value)"), "no measure starts at a sink")
set_value("f-measures-lead_time-to", "tellers")
b.wait("return document.getElementById('f-measures-lead_time-when') !== null")
check(b.js("return document.querySelectorAll('[data-measure=lead_time] [data-check]').length") == 3, "three customer types to pick from")
set_value("f-measures-lead_time-when", "due + 1 h")
b.wait("return document.querySelector('[data-measure=lead_time] .message')?.textContent.includes('`when` is a condition')", 10)
set_value("f-measures-lead_time-when", "due < now")
b.wait("return document.querySelector('[data-measure=lead_time] .message') === null && !document.getElementById('save').disabled", 10)
# Renaming an object renames it in the measures that name it.
click_obj("tellers")
b.wait("return document.querySelector('.panel h3')?.textContent === 'tellers'")
set_value("f-name", "counters")
define("measures")
b.wait("return document.getElementById('f-measures-lead_time-to')?.value === 'counters'", 10)
# A measure may end at the first of several objects (#318).
b.js("document.getElementById('f-measures-lead_time-to-add').click()")
b.wait("return document.getElementById('f-measures-lead_time-to-1') !== null", 10)
b.js("document.querySelectorAll('[data-measure=lead_time] [data-remove-place]')[1].click()")
b.wait("return document.getElementById('f-measures-lead_time-to-1') === null && document.getElementById('f-measures-lead_time-to')?.value === 'counters'", 10)
# A second measure: the customers waiting in both lines together.
b.js("document.getElementById('add-measure').click()")
b.wait("return document.querySelector('[data-measure=lead_time_2]') !== null")
set_value("f-measure-kind-lead_time_2", "level")
b.wait("return document.querySelectorAll('[data-measure=lead_time_2] [data-check]').length > 0")
check(b.js("return [...document.querySelectorAll('[data-measure=lead_time_2] [data-check]')].filter(c => c.checked).map(c => c.dataset.check)") == ["kiosk"], "a new level starts with the first server")
b.js("document.querySelector('[data-measure=lead_time_2] [data-check=kiosk]').click()")
b.js("document.querySelector('[data-measure=lead_time_2] [data-check=teller_line]').click()")
b.js("document.querySelector('[data-measure=lead_time_2] [data-check=advisor_line]').click()")
b.js("const i = document.querySelector('[data-measure=lead_time_2] input[aria-label]'); i.value = 'waiting'; i.dispatchEvent(new Event('change'))")
b.wait("return document.querySelector('[data-measure=waiting]') !== null && !document.getElementById('save').disabled", 10)
b.screenshot(f"{out}/18-measures.png")
set_value("save-message", "Measures", "input")
b.js("document.getElementById('save').click()")
b.wait("return document.getElementById('pending')?.textContent === 'all changes saved'", 10)
model = json.load(urllib.request.urlopen(url + "/api/v1/projects/bank-branch"))["tree"]
expected = {
    "lead_time": {"from": "door", "to": "counters", "when": "due < now"},
    "waiting": {"level": ["teller_line", "advisor_line"]},
}
check(model.get("measures") == expected, f"measures saved: {model.get('measures')}")
# Saving another change keeps them as they are.
define("experiment")
b.wait("return document.getElementById('f-experiment-seed') !== null", 10)
set_value("f-experiment-seed", "7")
b.wait("return document.getElementById('pending')?.textContent === '1 unsaved change'", 10)
set_value("save-message", "Another seed", "input")
b.js("document.getElementById('save').click()")
b.wait("return document.getElementById('pending')?.textContent === 'all changes saved'", 10)
model = json.load(urllib.request.urlopen(url + "/api/v1/projects/bank-branch"))["tree"]
check(model.get("measures") == expected, f"measures kept: {model.get('measures')}")
# A third: each customer's lateness as they leave (a formula for each part, issue #188).
define("measures")
b.wait("return document.getElementById('add-measure') !== null", 10)
b.js("document.getElementById('add-measure').click()")
b.wait("return document.querySelector('[data-measure=lead_time_2]') !== null")
set_value("f-measure-kind-lead_time_2", "record")
b.wait("return document.getElementById('f-measures-lead_time_2-record') !== null", 10)
set_value("f-measures-lead_time_2-record", "now - due")
set_value("f-measures-lead_time_2-at", "exit")
b.js("const i = document.querySelector('[data-measure=lead_time_2] input[aria-label]'); i.value = 'lateness'; i.dispatchEvent(new Event('change'))")
# (The status line above still lists an earlier step's unfinished decision, not this.)
b.wait("return document.querySelector('[data-measure=lateness]') !== null && document.querySelector('.field.error') === null", 10)
b.js("document.querySelector('[data-measure=lateness]').scrollIntoView({block: 'center'})")
time.sleep(0.2)
b.screenshot(f"{out}/34-record-measure.png")
set_value("save-message", "Lateness", "input")
b.js("document.getElementById('save').click()")
b.wait("return document.getElementById('pending')?.textContent === 'all changes saved'", 10)
detail = json.load(urllib.request.urlopen(url + "/api/v1/projects/bank-branch"))
check(detail["tree"]["measures"]["lateness"] == {"record": "now - due", "at": "exit"}, f"saved: {detail['tree']['measures'].get('lateness')}")
offered = [(m["object"], m["measure"], m["unit"]) for m in detail.get("measures", []) if m["object"] == "lateness"]
check(offered == [("lateness", "mean", "s"), ("lateness", "minimum", "s"), ("lateness", "maximum", "s")], f"lateness results: {offered}")
expected["lateness"] = {"record": "now - due", "at": "exit"}
# A fourth: a formula over time, the share of the time anyone waits for a teller (#224).
define("measures")
b.wait("return document.getElementById('add-measure') !== null", 10)
b.js("document.getElementById('add-measure').click()")
b.wait("return document.querySelector('[data-measure=lead_time_2]') !== null")
set_value("f-measure-kind-lead_time_2", "track")
b.wait("return document.getElementById('f-measures-lead_time_2-track') !== null", 10)
check(b.js("return document.getElementById('f-measures-lead_time_2-at')") is None, "a formula over time follows no part")
set_value("f-measures-lead_time_2-track", "teller_line.parts > 0")
b.js("const i = document.querySelector('[data-measure=lead_time_2] input[aria-label]'); i.value = 'anyone_waiting'; i.dispatchEvent(new Event('change'))")
b.wait("return document.querySelector('[data-measure=anyone_waiting]') !== null && document.querySelector('.field.error') === null", 10)
b.js("document.querySelector('[data-measure=anyone_waiting]').scrollIntoView({block: 'center'})")
time.sleep(0.2)
b.screenshot(f"{out}/34-track-measure.png")
set_value("save-message", "Anyone waiting", "input")
b.js("document.getElementById('save').click()")
b.wait("return document.getElementById('pending')?.textContent === 'all changes saved'", 10)
detail = json.load(urllib.request.urlopen(url + "/api/v1/projects/bank-branch"))
check(detail["tree"]["measures"]["anyone_waiting"] == {"track": "teller_line.parts > 0"}, f"saved: {detail['tree']['measures'].get('anyone_waiting')}")
offered = [(m["measure"], m["unit"]) for m in detail.get("measures", []) if m["object"] == "anyone_waiting"]
check([m for m, _ in offered] == ["mean", "minimum", "maximum"], f"anyone_waiting results: {offered}")
expected["anyone_waiting"] = {"track": "teller_line.parts > 0"}

# --- Costs: a closed section on each object, opened to set a rate.
b.go(url + "/modeling?project=bank-branch")
b.wait("return document.querySelector('.diagram > svg') !== null", 10)
define("resources")
b.wait("return document.getElementById('f-resources-teller-cost-per_hour') !== null", 10)
teller_cost = "document.getElementById('f-resources-teller-cost-per_hour').closest('details')"
check(b.js(f"return {teller_cost}.open") is False, "the cost section starts closed")
check(b.js("return document.getElementById('f-resources-teller-cost-overtime_per_hour') !== null"), "overtime rate with finish_work")
b.js(f"{teller_cost}.open = true")
set_value("f-resources-teller-cost-per_hour", "-5")
b.wait("return document.querySelector('.field.error .message')?.textContent.includes('a number of zero or more')", 10)
set_value("f-resources-teller-cost-per_hour", "")
b.wait("return document.getElementById('pending')?.textContent === 'all changes saved' && document.querySelector('.field.error') === null", 10)
check(b.js(f"return {teller_cost}.open") is True, "an emptied section stays open")
set_value("f-resources-teller-cost-per_hour", "30")
set_value("f-resources-teller-cost-overtime_per_hour", "45")
b.wait("return document.getElementById('pending')?.textContent === '1 unsaved change' && document.getElementById('f-resources-teller-cost-overtime_per_hour').value === '45'", 10)
check(b.js(f"return {teller_cost}.querySelector('summary').textContent") == "Cost · 2 rates", "the summary counts the rates")
check(b.js("return document.querySelector('[data-expose=\"resources.teller.cost.per_hour\"]') !== null"), "a rate can be a decision")
b.screenshot(f"{out}/18-costs.png")
set_value("save-message", "Teller costs", "input")
b.js("document.getElementById('save').click()")
b.wait("return document.getElementById('pending')?.textContent === 'all changes saved'", 10)
model = json.load(urllib.request.urlopen(url + "/api/v1/projects/bank-branch"))["tree"]
check(model["resources"]["teller"]["cost"] == {"per_hour": 30, "overtime_per_hour": 45}, f"cost saved: {model['resources']['teller'].get('cost')}")
detail = json.load(urllib.request.urlopen(url + "/api/v1/projects/bank-branch"))
measures = [(m["object"], m["measure"], m["unit"]) for m in detail.get("measures", [])]
check(("teller", "cost", "cost/h") in measures and ("model", "total cost", "cost/h") in measures, f"cost results offered: {[m for m in measures if 'cost' in m[1]]}")
# --- Data files: the Data tab lists them; a time and a source's arrivals read one.
b.go(url + "/modeling?project=bank-branch")
b.wait("return document.querySelector('.diagram > svg') !== null", 10)
define("data")
b.wait("return document.getElementById('data-empty') !== null", 10)
check(b.js("return document.getElementById('define-data').textContent") == "Data filesnone yet", "data files are a definition")
# The page sends the file chosen in the system's dialog; a test can't open that dialog.
service = "teller;minutes\n" + "".join(f"{['ana', 'bia'][i % 2]};{2 + (i * 7) % 5 * 0.5}\n" for i in range(40))
arrivals = "minute\n" + "".join(f"{600 + i * 1.5}\n" for i in range(200))
for name, text in [("service.csv", service), ("arrivals.csv", arrivals)]:
    request = urllib.request.Request(url + "/api/v1/projects/bank-branch/data", method="POST",
        data=json.dumps({"name": name, "text": text}).encode(), headers={"content-type": "application/json"})
    urllib.request.urlopen(request).close()
b.js("location.reload()")
# The tellers' counters (renamed above).
tree = json.load(urllib.request.urlopen(url + "/api/v1/projects/bank-branch"))["tree"]
counters = next(n for n, s in tree["servers"].items() if "teller" in s.get("needs", {}))
field = f"f-servers-{counters}-process_time"
b.wait(f"return {obj(counters)} !== null", 10)
click_obj(counters)
b.wait(f"return document.getElementById('{field}-kind') !== null", 10)
set_value(f"{field}-kind", "file")
b.wait(f"return document.getElementById('{field}')?.textContent === 'empirical(file: data/arrivals.csv, unit: min)'", 10)
set_value(f"{field}-file", "data/service.csv")
# A file with several columns: its last one, until another is picked.
b.wait(f"return document.getElementById('{field}')?.textContent === 'empirical(file: data/service.csv, column: minutes, unit: min)'", 10)
set_value(f"{field}-column", "teller")
b.wait("return document.querySelector('.field.error .message')?.textContent.includes('not a number')", 10)
set_value(f"{field}-column", "minutes")
b.wait(f"return document.getElementById('{field}')?.textContent === 'empirical(file: data/service.csv, column: minutes, unit: min)'", 10)
check(b.js(f"return document.getElementById('{field}-fit') === null"), "no fit for values from a file")
# Or a distribution fitted to the file when the model loads (#324).
set_value(f"{field}-draw", "gamma")
b.wait(f"return document.getElementById('{field}')?.textContent === 'gamma(fit: data/service.csv, column: minutes, unit: min)'", 10)
time.sleep(1.5)  # the model's check
b.wait("return document.querySelector('.field.error') === null", 10)
check(b.js(f"return document.getElementById('{field}-draw').value") == "gamma", "a fitted distribution reads back")
set_value(f"{field}-draw", "empirical")
b.wait(f"return document.getElementById('{field}')?.textContent === 'empirical(file: data/service.csv, column: minutes, unit: min)'", 10)
b.wait("return document.getElementById('pending')?.textContent === '1 unsaved change' && document.querySelector('.field.error') === null", 10)
b.screenshot(f"{out}/19-time-from-data.png")
click_obj("door")
# Rates on each day, by the date (#316): the formula needs the run's first date.
b.wait("return document.getElementById('f-sources-door-day_factor') !== null", 10)
set_value("f-sources-door-day_factor", "if(day_of_month <= 5, 1.4, 1)")
b.wait("return document.querySelector('.field.error .message')?.textContent.includes('needs a date for the run')", 10)
define("experiment")
b.wait("return document.getElementById('f-experiment-starts_on') !== null", 10)
set_value("f-experiment-starts_on", "2027-03-03")
b.wait("return document.querySelector('.field.error .message')?.textContent.includes('must be a Monday')", 10)
set_value("f-experiment-starts_on", "2027-03-01")
b.wait("return document.querySelector('.field.error') === null", 10)
click_obj("door")
b.wait("return document.getElementById('f-sources-door-day_factor')?.value === 'if(day_of_month <= 5, 1.4, 1)'", 10)
check("1st to the 5th" in b.js("return document.getElementById('f-sources-door-day_factor').closest('.field').nextElementSibling.textContent"), "the hint reads the date once there is one")
b.wait("return document.getElementById('f-arrivals-mode') !== null", 10)
set_value("f-arrivals-mode", "replay")
b.wait("return document.getElementById('f-arrival-times-file') !== null", 10)
set_value("f-arrival-times-file", "data/arrivals.csv")
b.wait("return document.getElementById('pending')?.textContent.endsWith('unsaved changes') && document.querySelector('.field.error') === null", 10)
b.screenshot(f"{out}/20-arrivals-from-data.png")
set_value("save-message", "Times from data", "input")
b.js("document.getElementById('save').click()")
b.wait("return document.getElementById('pending')?.textContent === 'all changes saved'", 10)
model = json.load(urllib.request.urlopen(url + "/api/v1/projects/bank-branch"))["tree"]
check(model["sources"]["door"].get("arrival_times") == {"file": "data/arrivals.csv", "unit": "min"}, f"arrival times: {model['sources']['door']}")
check("schedule" not in model["sources"]["door"] and "arrivals_per_hour" not in model["sources"]["door"], "replaying drops the rate and the source's shifts")
check("day_factor" not in model["sources"]["door"], "replaying drops the factor on the rates")
check(model["experiment"].get("starts_on") == "2027-03-01", f"the run's date: {model['experiment']}")
define("data")
b.wait("return document.getElementById('data-service.csv') !== null", 10)
check("service.csv" in b.js("return document.getElementById('define-data').textContent"), "the definition lists the files")
read_by = b.js("return document.getElementById('data-service.csv').querySelector('p b')?.textContent")
check(read_by == f"{counters}: process time", f"the file says who reads it: {read_by}")
check(b.js("return document.getElementById('data-arrivals.csv').querySelector('button.danger').disabled") is True, "a file the model reads can't be removed")
b.screenshot(f"{out}/21-data-tab.png")
# --- Variables, signals and held queues (Arena's Assign, Signal and Hold).
define("variables")
b.wait("return document.getElementById('add-variable') !== null", 10)
b.js("document.getElementById('add-variable').click()")
b.wait("return document.querySelector('[data-variable=counter_1]') !== null", 10)
set_value("f-variables-counter_1", "3")
b.screenshot(f"{out}/22-variables.png")
click_in_diagram("queue teller_line:")
b.wait("return document.getElementById('f-hold-mode') !== null", 10)
set_value("f-hold-mode", "condition")
b.wait("return document.getElementById('f-hold-until')?.value === 'counter_1 > 0'", 10)
b.wait("return document.getElementById('pending')?.textContent === '2 unsaved changes' && document.querySelector('.field.error') === null", 10)
set_value("f-hold-until", "counter_1 > uniform(0, 5)")
b.wait("return document.querySelector('.field.error .message')?.textContent.includes('draw at random')", 10)
set_value("f-hold-mode", "signal")
b.wait("return document.getElementById('f-hold-signal')?.value === 'release_teller_line'", 10)
# A signal nobody sends yet is an error until the sink sends it.
b.wait("return document.querySelector('.field.error .message')?.textContent.includes('no object sends the signal')", 10)
set_value("f-hold-sender", "exit")
set_value("f-hold-releases", "2")
b.wait("return document.querySelector('.field.error') === null && document.getElementById('pending')?.textContent.endsWith('unsaved changes')", 10)
b.screenshot(f"{out}/23-hold-signal.png")
click_obj("exit")
b.wait("return document.getElementById('add-set') !== null", 10)
check(b.js("return document.getElementById('add-set').textContent") == "+ Set a variable", "a sink sets variables only")
check(b.js("return document.getElementById('f-signals').value") == "release_teller_line", "the sink sends the signal")
b.js("document.getElementById('add-set').click()")
b.wait("return document.querySelector('[data-set=counter_1]') !== null", 10)
set_value_selector = "document.querySelector('[data-set=counter_1]')"
b.js(f"const i = {set_value_selector}; i.value = 'counter_1 + 1'; i.dispatchEvent(new Event('change'))")
b.wait("return document.querySelector('.field.error') === null && document.querySelector('[data-set=counter_1]')?.value === 'counter_1 + 1'", 10)
b.screenshot(f"{out}/24-sink-sets.png")
set_value("save-message", "Teller line waits for the exit", "input")
b.js("document.getElementById('save').click()")
b.wait("return document.getElementById('pending')?.textContent === 'all changes saved'", 10)
model = json.load(urllib.request.urlopen(url + "/api/v1/projects/bank-branch"))["tree"]
check(model["queues"]["teller_line"].get("hold") == {"signal": "release_teller_line", "releases": 2}, f"hold: {model['queues']['teller_line'].get('hold')}")
check(model["sinks"]["exit"] == {"signals": "release_teller_line", "sets": {"counter_1": "counter_1 + 1"}}, f"sink: {model['sinks']['exit']}")
check(str(model["variables"]["counter_1"]) == "3", f"variables: {model['variables']}")
# --- Value-added time: a server's checkbox; and another tool's terms (issue #88).
b.go(url + "/modeling?project=bank-branch")
b.wait(f"return {obj('kiosk')} !== null", 10)
click_obj("kiosk")
b.wait("return document.getElementById('f-value-added') !== null", 10)
b.js("document.getElementById('f-value-added').click()")
b.wait("return document.getElementById('pending')?.textContent === '1 unsaved change'", 10)
b.js("document.querySelector('[data-theme-picker]').click()")
b.wait("return document.querySelector('[data-terms=arena]') !== null", 10)
b.js("document.querySelector('[data-terms=arena]').click()")
b.wait("return document.querySelector('#properties .kind')?.textContent === 'Server · Arena: Process'", 10)
b.js("document.getElementById('show-components').click()")
b.wait("return document.querySelector('#add-source .term')?.textContent === 'Arena: Create'", 10)
b.screenshot(f"{out}/25-arena-terms.png")
b.js("document.querySelector('[data-terms=plant-simulation]').click()")
b.wait("return document.querySelector('#add-sink .term')?.textContent === 'Plant Simulation: Drain'", 10)
b.wait("return document.querySelector('[data-terms=plant-simulation]')?.getAttribute('aria-pressed') === 'true'", 10)
b.screenshot(f"{out}/25b-plant-simulation-terms.png")
b.js("document.querySelector('[data-terms=none]').click()")
b.wait("return document.querySelector('#add-source .term') === null", 10)
b.js("document.dispatchEvent(new MouseEvent('mousedown', {bubbles: true}))")
set_value("save-message", "The kiosk adds value", "input")
b.js("document.getElementById('save').click()")
b.wait("return document.getElementById('pending')?.textContent === 'all changes saved'", 10)
model = json.load(urllib.request.urlopen(url + "/api/v1/projects/bank-branch"))["tree"]
check(model["servers"]["kiosk"].get("value_added") is True, f"value added: {model['servers']['kiosk']}")
detail = json.load(urllib.request.urlopen(url + "/api/v1/projects/bank-branch"))
names = [(m["object"], m["measure"]) for m in detail.get("measures", [])]
check(("exit", "value-added share") in names, f"value-added results offered: {[n for n in names if n[0] == 'exit']}")
# With costs too, each part's cost is split the same way (issue #187): on a fresh copy of the
# bank, serving adds value, staff cost by the hour and a customer's wait has a cost.
check(("exit", "value-added time") in names, "value-added rows")
from_fixture("bank-branch", "bank-costs")
b.go(url + "/modeling?project=bank-costs")
b.wait("return document.querySelector('.diagram > svg') !== null", 10)
b.js("""batch(() => {
  setChange('servers.tellers.value_added', true);
  setChange('servers.advisors.value_added', true);
  setChange('resources.teller.cost', { per_hour: 30 });
  setChange('resources.advisor.cost', { per_hour: 45 });
  setChange('queues.teller_line.cost', { per_part_hour: 20 });
  setChange('queues.advisor_line.cost', { per_part_hour: 20 });
})""")
b.wait("return document.getElementById('pending')?.textContent === '6 unsaved changes' && !document.querySelector('.status:not(.ok)')", 10)
set_value("save-message", "Costs and value added", "input")
b.js("document.getElementById('save').click()")
b.wait("return document.getElementById('pending')?.textContent === 'all changes saved'", 10)
detail = json.load(urllib.request.urlopen(url + "/api/v1/projects/bank-costs"))
names = [(m["object"], m["measure"]) for m in detail.get("measures", [])]
check(("exit", "waiting cost") in names and ("model", "cost not on parts") in names, f"cost split offered: {[n for n in names if 'cost' in n[1]]}")
b.js("document.getElementById('run').click()")
b.wait("return document.querySelector('iframe.report')?.contentDocument?.querySelectorAll('h3 + p + .card svg').length > 0", 180)
time.sleep(1)
b.js("const d = document.querySelector('iframe.report').contentDocument; [...d.querySelectorAll('h3')].find(h => h.textContent.startsWith('Where each'))?.scrollIntoView({block: 'start'})")
time.sleep(0.5)
b.screenshot(f"{out}/33-cost-split.png")
b.js("document.getElementById('close-run').click()")
b.wait("return document.querySelector('.diagram > svg') !== null", 10)
# --- Named distributions (#171): defined once, used by two machines, renamed everywhere.
b.go(url + "/modeling?project=two-cells")
b.wait("return document.querySelector('.diagram > svg') !== null", 10)
define("distributions")
b.wait("return document.getElementById('add-distribution') !== null", 10)
b.js("document.getElementById('add-distribution').click()")
b.wait("return document.querySelector('[data-distribution=distribution_1]') !== null", 10)
b.js("const i = document.querySelector('[data-distribution-name=distribution_1]'); i.value = 'milling'; i.dispatchEvent(new Event('change'))")
b.wait("return document.querySelector('[data-distribution=milling]') !== null", 10)
check(b.js("return document.getElementById('f-distributions-milling-kind').querySelector('option[value=named]')") is None, "a definition can't name another")
for mill in ["mill_a", "mill_b"]:
    click_obj(mill)
    b.wait(f"return document.getElementById('f-servers-{mill}-process_time-kind') !== null", 10)
    set_value(f"f-servers-{mill}-process_time-kind", "named")
    b.wait(f"return document.getElementById('f-servers-{mill}-process_time')?.textContent === 'milling'", 10)
check(b.js("return document.getElementById('f-servers-mill_b-process_time-fit')") is None, "no fitting a named distribution in its users")
define("distributions")
used = b.js("return document.querySelector('[data-distribution=milling] p.hint').textContent")
check("mill a: process time" in used and "mill b: process time" in used, f"who uses it: {used}")
check(b.js("return document.querySelector('[data-distribution=milling] button').disabled"), "a distribution in use can't be removed")
b.js("const i = document.querySelector('[data-distribution-name=milling]'); i.value = 'machining'; i.dispatchEvent(new Event('change'))")
b.wait("return document.querySelector('[data-distribution=machining] p.hint')?.textContent.includes('mill a: process time')", 10)
b.wait("return document.querySelector('.field.error') === null && !document.querySelector('.status:not(.ok)')", 10)
b.screenshot(f"{out}/30-named-distribution.png")
set_value("save-message", "Both mills from one distribution", "input")
b.js("document.getElementById('save').click()")
b.wait("return document.getElementById('pending')?.textContent === 'all changes saved'", 10)
model = json.load(urllib.request.urlopen(url + "/api/v1/projects/two-cells"))["tree"]
check(model.get("distributions") == {"machining": "exponential(1 min)"}, f"distributions: {model.get('distributions')}")
check(model["servers"]["mill_a"]["process_time"] == "machining" and model["servers"]["mill_b"]["process_time"] == "machining", "both mills use it by name")
# --- Several decisions at once: every combination, then the best in stages (issues #99, #159).
from_template("conveyor-line")
b.go(url + "/simulation?project=conveyor-line")
b.wait("return document.getElementById('find-best') !== null", 10)
b.js("document.getElementById('find-best').click()")
b.wait("return document.getElementById('finding') !== null", 10)
checked = b.js("return [...document.querySelectorAll('#finding input[type=checkbox]')].filter(c => c.checked).map(c => c.id)")
check(checked == ["find-dec-buffer", "find-dec-lathe_maintenance"], f"the first two decisions: {checked}")
check("Tries 12 combinations" in b.js("return document.getElementById('finding').textContent"), b.js("return document.getElementById('finding').textContent"))
b.screenshot(f"{out}/26-find-best.png")
b.js("document.getElementById('find-start').click()")
b.wait("return document.getElementById('selection') !== null", 180)
text = b.js("return document.getElementById('selection').textContent")
check(text.startswith("Best for Parts shipped per hour"), text)
b.wait("return document.getElementById('announce-status').textContent.startsWith('Best for Parts shipped per hour: ')", 5)
check(b.js("return document.getElementById('comparison') !== null"), "the last stage's comparison is shown")
b.screenshot(f"{out}/27-best-combination.png")
# Three decisions: too many combinations, so a local search (issue #159).
b.js("document.getElementById('find-best').click()")
b.wait("return document.getElementById('find-dec-mill') !== null", 10)
b.js("document.getElementById('find-dec-mill').click()")
b.wait("return document.getElementById('finding-hint')?.textContent.includes('searches')", 10)
check(b.js("return document.getElementById('find-start').disabled") is False, "three decisions can be searched")
b.screenshot(f"{out}/28-find-best-values.png")
b.js("document.getElementById('find-start').click()")
b.wait("return document.getElementById('selection')?.textContent.startsWith('Best values for')", 600)
steps = b.js("return document.querySelectorAll('#selection .search-path li').length")
text = b.js("return document.getElementById('selection').textContent")
check(steps >= 1 and ("one step away" in text), f"the search says where it went: {steps} steps; {text}")
b.screenshot(f"{out}/29-best-values.png")
# A target on another key result (#159): nothing keeps a lead time of a second.
b.js("document.getElementById('find-best').click()")
b.wait("return document.getElementById('find-limit-result') !== null", 10)
set_value("find-limit-result", "Lead time")
b.wait("return document.getElementById('find-limit-value') !== null", 10)
check(b.js("return document.getElementById('find-start').disabled") is True, "a target needs a value")
set_value("find-limit-value", "1 s")
b.wait("return document.getElementById('find-start').disabled === false", 10)
b.js("document.getElementById('find-start').click()")
b.wait("return document.getElementById('selection')?.textContent.includes('None of the')", 300)
check("keeps Lead time at most 1 s" in b.js("return document.getElementById('selection').textContent"), b.js("return document.getElementById('selection').textContent"))
# Three decisions, looking wider first, with a target every combination keeps.
b.js("document.getElementById('find-best').click()")
b.wait("return document.getElementById('find-dec-mill') !== null", 10)
b.js("document.getElementById('find-dec-mill').click()")
b.wait("return document.getElementById('find-wide') !== null", 10)
b.js("document.getElementById('find-wide').click()")
set_value("find-limit-result", "Lead time")
b.wait("return document.getElementById('find-limit-value') !== null", 10)
set_value("find-limit-value", "1 d")
b.wait("return document.getElementById('find-start').disabled === false", 10)
b.screenshot(f"{out}/36-find-with-target.png")
b.js("document.getElementById('find-start').click()")
b.wait("return document.getElementById('selection')?.textContent.startsWith('Best values for')", 900)
first = b.js("return document.querySelector('#selection .search-path li')?.textContent")
check(first.startswith("Looked wider"), f"the wider look comes first: {first}")
check(b.js("return document.getElementById('selection-limit')?.textContent.startsWith('It keeps Lead time at most 1 d')"), b.js("return document.getElementById('selection-limit')?.textContent"))
b.screenshot(f"{out}/37-best-values-with-target.png")
# --- A failure every N parts: the uptime becomes a count, and back (issue #184).
b.go(url + "/modeling?project=conveyor-line")
b.wait(f"return {obj('mill')} !== null", 10)
click_obj("mill")
b.wait("return document.getElementById('f-servers-mill-failures-0-counts') !== null", 10)
set_value("f-servers-mill-failures-0-counts", "parts")
b.wait("return document.getElementById('f-servers-mill-failures-0-uptime')?.value === '500'", 10)
check(b.js("return document.querySelector('label[for=f-servers-mill-failures-0-uptime]').textContent.startsWith('Parts between failures')"), "the uptime is a number of parts")
b.wait("return document.querySelector('.field.error') === null && !document.querySelector('.status:not(.ok)')", 10)
b.js("document.getElementById('f-servers-mill-failures-0-uptime').scrollIntoView({block: 'center'})")
time.sleep(0.2)
b.screenshot(f"{out}/31-failure-every-n-parts.png")
b.js("document.getElementById('undo').click()")
b.wait("return document.getElementById('f-servers-mill-failures-0-counts')?.value === 'busy_time'", 10)
check(b.js("return [...document.querySelectorAll('#properties label')].some(l => l.textContent.startsWith('Uptime between failures'))"), "one undo puts back the counts and the time uptime")
# --- Objects and connections have a ? to their kind's page of the documentation.
from_template("conveyor-line", "help-line")
b.go(url + "/modeling?project=help-line")
b.wait("return document.querySelector('[data-object=mill]') !== null", 10)
click_obj("mill")
b.wait("return document.getElementById('f-name')?.value === 'mill'", 10)
check(b.js("return document.querySelector('h3 .help-link')?.href") == url + "/docs/objects/servers/", "a server links to Servers")
click_in_diagram("conveyor c1:")
b.wait("return document.getElementById('f-name')?.value === 'c1'", 10)
check(b.js("return document.querySelector('h3 .help-link')?.href") == url + "/docs/objects/conveyors/", "a conveyor links to Conveyors")
# --- Tables (issue #190): a data file used as a table, and a process time from its column.
from_template("conveyor-line", "tables-line")
request = urllib.request.Request(url + "/api/v1/projects/tables-line/data", method="POST",
    data=json.dumps({"name": "machines.csv", "text": "type;lathe [min];mill [min]\npart;0,8;0,9\n"}).encode(), headers={"content-type": "application/json"})
urllib.request.urlopen(request).close()
b.go(url + "/modeling?project=tables-line")
b.wait("return document.querySelector('.diagram > svg') !== null", 10)
define("data")
b.wait("return document.querySelector('[data-use-table=\"machines.csv\"]') !== null", 10)
b.js("document.querySelector('[data-use-table=\"machines.csv\"]').click()")
b.wait("return document.querySelector('[data-table=machines]') !== null", 10)
check("machines.lathe" in b.js("return document.querySelector('[data-table=machines]').textContent"), "formulas read its columns")
b.screenshot(f"{out}/35-table.png")
click_obj("lathe")
b.wait("return document.getElementById('f-servers-lathe-process_time-kind') !== null", 10)
check(b.js("return [...document.getElementById('f-servers-lathe-process_time-kind').options].some(o => o.value === 'table')"), "a process time can come from a table")
set_value("f-servers-lathe-process_time-kind", "table")
b.wait("return document.getElementById('f-servers-lathe-process_time-column')?.value === 'machines.lathe'", 10)
b.wait("return document.querySelector('.field.error') === null && !document.querySelector('.status:not(.ok)')", 10)
set_value("save-message", "Lathe time from the machines table", "input")
b.js("document.getElementById('save').click()")
b.wait("return document.getElementById('pending')?.textContent === 'all changes saved'", 10)
tree = json.load(urllib.request.urlopen(url + "/api/v1/projects/tables-line"))["tree"]
check(tree["tables"] == {"machines": {"file": "data/machines.csv", "key": "type"}}, f"table saved: {tree.get('tables')}")
check(tree["servers"]["lathe"]["process_time"] == "machines.lathe", f"process time: {tree['servers']['lathe']['process_time']}")
# A value of the table written over the file's, which can be a decision (issue #314).
define("data")
b.wait("return document.querySelector('[data-cell-add=machines]') !== null", 10)
b.js("document.querySelector('[data-cell-add=machines]').click()")
b.wait("return document.getElementById('f-tables-machines-rows-part-lathe')?.value === '0.8'", 10)
set_value("f-tables-machines-rows-part-lathe", "1.2")
b.wait("return document.getElementById('f-tables-machines-rows-part-lathe')?.value === '1.2' && document.querySelector('[data-expose=\"tables.machines.rows.part.lathe\"]') !== null", 10)
b.wait("return document.querySelector('.field.error') === null && !document.querySelector('.status:not(.ok)')", 10)
b.screenshot(f"{out}/35-table-values.png")
b.js("document.querySelector('[data-cell-drop=\"part.lathe\"]').click()")
b.wait("return document.getElementById('f-tables-machines-rows-part-lathe') === null", 10)
# A number worked out from a variable (issue #314): typed where the number goes,
# drawn as what it works out to, and following the variable's rename.
define("variables")
b.wait("return document.getElementById('add-variable') !== null", 10)
b.js("document.getElementById('add-variable').click()")
b.wait("return document.querySelector('[data-variable]') !== null", 10)
rename_variable = lambda new: b.js(f"const i = document.querySelector('[data-variable]'); i.value = '{new}'; i.dispatchEvent(new Event('change'))")
rename_variable("lanes")
b.wait("return document.querySelector('[data-variable=lanes]') !== null", 10)
set_value("f-variables-lanes", "2")
click_obj("lathe")
b.wait("return document.getElementById('f-servers-lathe-capacity') !== null", 10)
set_value("f-servers-lathe-capacity", "lanes * 2")
b.wait("return document.getElementById('f-servers-lathe-capacity')?.value === 'lanes * 2'", 10)
b.wait("return document.querySelector('.field.error') === null && !document.querySelector('.status:not(.ok)')", 10)
check(b.js("return numberOf('max(lanes, 1) * (3 - 1) / 2', currentTree())") == 2, "the page works a formula out")
check(b.js("return graphOf(currentTree()).units.lathe") == 4, "the lathe is drawn with its four units")
# An object's name can't have a hyphen: formulas would read it as a minus.
b.js("rename('servers', 'lathe', 'lathe-1')")
b.wait("return document.body.textContent.includes('“lathe-1” can\\'t be used')", 10)
check(b.js("return 'lathe' in currentTree().servers && !('lathe-1' in currentTree().servers)"), "a name with a hyphen isn't taken")
# Its rename is followed by the fixed time before a list too, whose own words (a column, say) aren't variables.
was = b.js("return currentTree().servers.lathe.process_time")
b.js("setChange('servers.lathe.process_time', 'lanes min + empirical(file: data/x.csv, column: lanes, unit: min)')")
define("variables")
b.wait("return document.querySelector('[data-variable=lanes]') !== null", 10)
# A newer word of formulas can be a name of the model's own; an older one can't.
rename_variable("month")
b.wait("return currentTree().servers.lathe.capacity === 'month * 2'", 10)
define("variables")
b.wait("return document.querySelector('[data-variable=month]') !== null", 10)
rename_variable("weekday")
b.wait("return document.body.textContent.includes('“weekday” can\\'t be used')", 10)
check(b.js("return currentTree().servers.lathe.capacity") == "month * 2", "a word formulas use isn't taken as a name")
rename_variable("lanes")
b.wait("return currentTree().servers.lathe.capacity === 'lanes * 2'", 10)
define("variables")
b.wait("return document.querySelector('[data-variable=lanes]') !== null", 10)
rename_variable("open_lanes")
b.wait("return currentTree().servers.lathe.capacity === 'open_lanes * 2'", 10)
check(b.js("return currentTree().servers.lathe.process_time") == "open_lanes min + empirical(file: data/x.csv, column: lanes, unit: min)", "the fixed time follows the rename, the column doesn't")
# Nor are the words of a distribution fitted to a file.
b.js("setChange('servers.lathe.process_time', 'gamma(fit: open_lanes/x.csv, column: open_lanes, unit: min)')")
define("variables")
b.wait("return document.querySelector('[data-variable=open_lanes]') !== null", 10)
rename_variable("lanes")
b.wait("return currentTree().servers.lathe.capacity === 'lanes * 2'", 10)
check(b.js("return currentTree().servers.lathe.process_time") == "gamma(fit: open_lanes/x.csv, column: open_lanes, unit: min)", "a fitted distribution's file and column don't follow the rename")
b.wait("return document.querySelector('[data-variable=lanes]') !== null", 10)
rename_variable("open_lanes")
b.wait("return currentTree().servers.lathe.capacity === 'open_lanes * 2'", 10)
b.js("setChange('servers.lathe.process_time', arguments[0])", was)
click_obj("lathe")
b.wait("return document.getElementById('f-servers-lathe-capacity') !== null", 10)
set_value("f-servers-lathe-capacity", "open_lanes * 0.3")
b.wait("return document.querySelector('.field.error')?.textContent.includes('is 0.6 with the variables')", 10)
# --- Walking units (issue #189): a teller also staffs the kiosk, and walks between them.
from_fixture("bank-branch", "walk-bank")
b.go(url + "/modeling?project=walk-bank")
b.wait("return document.querySelector('.diagram > svg') !== null", 10)
b.js("setChange('servers.kiosk.needs', { teller: 1 })")
define("resources")
b.wait("return document.getElementById('f-walks-teller') !== null", 10)
walks = "document.querySelector('[data-resource=teller]').closest('.resource').querySelector('details[data-section=walks]')"
check(b.js(f"return {walks}.open") is False, "Walks starts closed")
b.js(f"{walks}.open = true")
b.js("document.getElementById('f-walks-teller').click()")
b.wait("return document.getElementById('f-resources-teller-walks-speed') !== null", 10)
tree_walks = b.js("return currentTree().resources.teller.walks")
check(tree_walks["home"] == "kiosk" and "tellers" in tree_walks["distances"].get("kiosk", {}), f"distances from the drawing: {tree_walks}")
b.wait("return document.querySelector('.field.error') === null && !document.querySelector('.status:not(.ok)')", 10)
b.js(f"{walks}.scrollIntoView({{block: 'center'}})")
time.sleep(0.2)
b.screenshot(f"{out}/38-walking.png")
set_value("save-message", "Tellers walk to the kiosk", "input")
b.js("document.getElementById('save').click()")
b.wait("return document.getElementById('pending')?.textContent === 'all changes saved'", 10)
detail = json.load(urllib.request.urlopen(url + "/api/v1/projects/walk-bank"))
offered = [m["measure"] for m in detail.get("measures", []) if m["object"] == "teller"]
check("walking" in offered and "meters walked" in offered, f"walking results: {offered}")
# --- Preemption (issue #191): priority customers take a counter from a quick one.
from_fixture("bank-branch", "preempt-bank")
b.go(url + "/modeling?project=preempt-bank")
b.wait("return document.querySelector('[data-connection=teller_line]') !== null", 10)
b.js("setChange('queues.teller_line.patience', null)")
b.js("document.querySelector('[data-connection=teller_line]').dispatchEvent(new MouseEvent('click', {bubbles: true}))")
b.wait("return document.getElementById('f-queue-preempts') !== null", 10)
b.js("document.getElementById('f-queue-preempts').click()")
b.wait("return document.getElementById('f-queues-teller_line-on_preempt') !== null", 10)
b.wait("return document.querySelector('.field.error') === null && !document.querySelector('.status:not(.ok)')", 10)
b.screenshot(f"{out}/39-preemption.png")
set_value("save-message", "Priority customers go first", "input")
b.js("document.getElementById('save').click()")
b.wait("return document.getElementById('pending')?.textContent === 'all changes saved'", 10)
detail = json.load(urllib.request.urlopen(url + "/api/v1/projects/preempt-bank"))
check(detail["tree"]["queues"]["teller_line"].get("preempts") is True, f"saved: {detail['tree']['queues']['teller_line']}")
check(("tellers", "preempted") in [(m["object"], m["measure"]) for m in detail.get("measures", [])], "preemptions offered as a result")
# --- Match and Search (issue #223): two queues held until matched, and an order by a formula.
from_fixture("bank-branch", "match-bank")
b.go(url + "/modeling?project=match-bank")
b.wait("return document.querySelector('[data-connection=teller_line]') !== null", 10)
b.js("document.querySelector('[data-connection=teller_line]').dispatchEvent(new MouseEvent('click', {bubbles: true}))")
b.wait("return document.getElementById('f-hold-mode') !== null", 10)
set_value("f-hold-mode", "match")
b.wait("return document.querySelector('#f-hold-match [data-match=advisor_line]') !== null", 10)
if not b.js("return document.querySelector('#f-hold-match [data-match=advisor_line]').checked"):
    b.js("document.querySelector('#f-hold-match [data-match=advisor_line]').click()")
b.wait("return document.querySelector('#f-hold-match [data-match=advisor_line]')?.checked === true", 10)
# The first other queue comes ticked: untick it, to match with the advisors' line alone.
b.js("const e = document.querySelector('#f-hold-match [data-match=entrance]'); if (e?.checked) e.click()")
b.wait("return document.querySelector('#f-hold-match [data-match=entrance]')?.checked === false", 10)
set_value("f-queue-order", "highest:=")
b.wait("return document.getElementById('f-queue-order-formula') !== null", 10)
# A formula that isn't one: the field says so, after the check.
set_value("f-queue-order-formula", "nonsense - now")
b.wait("return document.querySelector('.field.error') !== null", 10)
b.wait("return document.getElementById('announce-status')?.textContent === '1 problem in the model'", 5)
set_value("f-queue-order-formula", "type == priority")
time.sleep(0.6)
b.wait("return document.querySelector('.field.error') === null && !document.querySelector('.status:not(.ok)')", 10)
b.wait("return document.getElementById('announce-status')?.textContent === 'No problems in the model'", 5)
b.screenshot(f"{out}/39b-match.png")
tree = b.js("return JSON.stringify(currentTree().queues.teller_line)")
check('"match":["advisor_line"]' in tree and '"highest":"type == priority"' in tree, f"match and formula order: {tree}")
b.js("document.querySelector('[data-connection=advisor_line]').dispatchEvent(new MouseEvent('click', {bubbles: true}))")
b.wait("return document.getElementById('f-hold-matched-by') !== null", 10)
check("teller_line" in b.js("return document.getElementById('f-hold-matched-by').textContent"), "the matched queue says who holds it")
# --- Energy (issue #194): the mill's power in each state, and the price of a kWh.
from_template("conveyor-line", "energy-line")
b.go(url + "/modeling?project=energy-line")
b.wait(f"return {obj('mill')} !== null", 10)
click_obj("mill")
energy = "document.querySelector('#properties details[data-section=energy]')"
b.wait(f"return {energy} !== null", 10)
check(b.js(f"return {energy}.open") is False, "Energy starts closed")
b.js(f"{energy}.open = true")
set_value("f-servers-mill-energy-working", "11 kW")
b.wait("return document.getElementById('f-energy-price') !== null", 10)
set_value("f-servers-mill-energy-idle", "2")
set_value("f-energy-price", "0.2")
b.wait("return document.querySelector('.field.error') === null && !document.querySelector('.status:not(.ok)')", 10)
b.js(f"{energy}.scrollIntoView({{block: 'center'}})")
time.sleep(0.2)
b.screenshot(f"{out}/40-energy.png")
set_value("save-message", "The mill's power", "input")
b.js("document.getElementById('save').click()")
b.wait("return document.getElementById('pending')?.textContent === 'all changes saved'", 10)
detail = json.load(urllib.request.urlopen(url + "/api/v1/projects/energy-line"))
check(detail["tree"]["servers"]["mill"]["energy"] == {"working": "11 kW", "idle": 2} and detail["tree"]["energy_price"] == 0.2, f"saved: {detail['tree']['servers']['mill'].get('energy')}, {detail['tree'].get('energy_price')}")
offered = [(m["object"], m["measure"]) for m in detail.get("measures", [])]
check(("mill", "mean power (kW)") in offered and ("model", "energy per part (kWh)") in offered and ("energy", "cost") in offered, f"energy results: {[o for o in offered if 'energy' in o[0] or 'power' in o[1]]}")
# --- Connections drawn as roads, aisles, roller tables (issue #220): the transport as a
# road, the racks as an area on the floor; only the picture changes.
from_template("warehouse", "looks-warehouse")
b.go(url + "/modeling?project=looks-warehouse")
b.wait("return document.querySelector('[data-connection=to_racks]') !== null", 10)
b.js("document.querySelector('[data-connection=to_racks]').dispatchEvent(new MouseEvent('click', {bubbles: true}))")
b.wait("return document.getElementById('f-drawn-connection') !== null", 10)
check(b.js("return [...document.getElementById('f-drawn-connection').options].map(o => o.value)") == ["route", "aisle", "road"], "a transport's looks")
set_value("f-drawn-connection", "road")
b.js("document.querySelector('[data-connection=racks]').dispatchEvent(new MouseEvent('click', {bubbles: true}))")
b.wait("return document.getElementById('f-drawn-connection')?.options[0].value === 'lane'", 10)
set_value("f-drawn-connection", "floor_area")
b.wait("return document.getElementById('pending')?.textContent === 'unsaved layout'", 10)
b.screenshot(f"{out}/40c-connection-looks.png")
set_value("save-message", "A road and a floor area", "input")
b.js("document.getElementById('save').click()")
b.wait("return document.getElementById('pending')?.textContent === 'all changes saved'", 10)
saved = json.load(urllib.request.urlopen(url + "/api/v1/projects/looks-warehouse"))
check(saved["layout"].get("connections") == {"to_racks": {"model": "road"}, "racks": {"model": "floor_area"}}, f"saved: {saved['layout'].get('connections')}")
# --- A floor under the drawing (issue #219): chosen under Appearance in the bar on the left,
# saved in the layout, and reaching every edge of the diagram.
def pick_look(item):
    if b.js("return document.getElementById('side-appearance').hidden"):
        b.js("document.getElementById('show-appearance').click()")
    b.wait(f"return document.getElementById('look-{item}')?.disabled === false", 10)
    b.js(f"document.getElementById('look-{item}').click()")

from_template("warehouse", "floor-warehouse")
b.go(url + "/modeling?project=floor-warehouse")
pick_look("floor")
b.wait("return document.getElementById('f-floor') !== null", 10)
check(b.js("return document.querySelector('.diagram .floor')") is None, "plain by default")
check(b.js("return document.querySelector('.definition h3 .help-link')?.href") == url + "/docs/models/#layout-files", "the floor's ? goes to layout files")
set_value("f-floor", "concrete")
b.wait("return document.querySelector('.diagram .floor[data-floor=concrete]') !== null", 10)
check(b.js("return document.getElementById('look-floor').textContent") == "FloorConcrete, with a 1 m grid", "the list says which floor")
covers = b.js("""const s = document.querySelector('.diagram > svg').getBoundingClientRect(),
  f = document.querySelector('.diagram .floor rect').getBoundingClientRect();
  return f.left <= s.left && f.top <= s.top && f.right >= s.right && f.bottom >= s.bottom""")
check(covers, "the floor covers the whole diagram")
b.screenshot(f"{out}/40b-floor.png")
set_value("save-message", "Concrete floor", "input")
b.js("document.getElementById('save').click()")
b.wait("return document.getElementById('pending')?.textContent === 'all changes saved'", 10)
saved = json.load(urllib.request.urlopen(url + "/api/v1/projects/floor-warehouse"))["layout"]
check(saved.get("floor") == {"model": "concrete"}, f"the floor is saved with the layout: {saved.get('floor')}")
b.go(url + "/modeling?project=floor-warehouse")
b.wait("return document.querySelector('.diagram .floor[data-floor=concrete]') !== null", 10)
pick_look("floor")
b.wait("return document.getElementById('f-floor') !== null", 10)
set_value("f-floor", "plain")
b.wait("return document.querySelector('.diagram .floor') === null", 10)
b.js("document.getElementById('show-components').click()")
# --- A floor plan image behind the drawing (issue #221): one of the project's images,
# placed and faded under Appearance › Floor plan, saved in the layout.
from_template("conveyor-line", "plan-line")
import struct, zlib
def png(w, h):
    raw = b"".join(b"\x00" + bytes([200, 200, 190]) * w for _ in range(h))
    chunk = lambda t, d: struct.pack(">I", len(d)) + t + d + struct.pack(">I", zlib.crc32(t + d) & 0xffffffff)
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", w, h, 8, 2, 0, 0, 0)) + chunk(b"IDAT", zlib.compress(raw)) + chunk(b"IEND", b"")
request = urllib.request.Request(url + "/api/v1/projects/plan-line/images/plan.png", method="PUT", data=png(40, 20))
urllib.request.urlopen(request).close()
b.go(url + "/modeling?project=plan-line")
pick_look("plan")
b.wait("return document.getElementById('floor-plan-image')?.options.length === 2", 10)
set_value("floor-plan-image", "plan.png")
b.wait("return document.getElementById('floor-plan-width') !== null && document.querySelector('.diagram image.floor-plan') !== null", 10)
set_value("floor-plan-width", "30")
b.wait("return document.querySelector('.diagram image.floor-plan')?.getAttribute('width') === '30'", 10)
check(b.js("return document.querySelector('.diagram image.floor-plan').getAttribute('href')").endswith("/projects/plan-line/images/plan.png"), "the diagram shows the project's image")
check(b.js("return document.getElementById('look-plan').textContent") == "Floor planplan.png", "the list names the image")
b.screenshot(f"{out}/40d-floor-plan.png")
set_value("floor-plan-opacity", "0.3")
b.wait("return document.querySelector('.diagram image.floor-plan')?.getAttribute('opacity') === '0.3'", 10)
set_value("save-message", "Floor plan", "input")
b.js("document.getElementById('save').click()")
b.wait("return document.getElementById('pending')?.textContent === 'all changes saved'", 10)
saved = json.load(urllib.request.urlopen(url + "/api/v1/projects/plan-line"))["layout"]["background"]
check(saved and saved["image"] == "plan.png" and saved["width"] == 30 and saved["opacity"] == 0.3, f"the floor plan is saved with the layout: {saved}")
# --- Input uncertainty (issue #192): the mill's times from 15 observations, resampled.
from_template("conveyor-line", "iu-line")
mill_times = "minutes\n" + "".join(f"{0.6 + (i * 7) % 15 * 0.04:.2f}\n" for i in range(15))
request = urllib.request.Request(url + "/api/v1/projects/iu-line/data", method="POST",
    data=json.dumps({"name": "mill.csv", "text": mill_times}).encode(), headers={"content-type": "application/json"})
urllib.request.urlopen(request).close()
b.go(url + "/modeling?project=iu-line")
b.wait("return document.querySelector('.diagram > svg') !== null", 10)
b.js("setChange('servers.mill.process_time', 'empirical(file: data/mill.csv, column: minutes, unit: min)')")
define("experiment")
b.wait("return document.getElementById('f-input-uncertainty') !== null", 10)
b.js("document.querySelector('details[data-section=input-uncertainty]').open = true")
b.js("document.getElementById('f-input-uncertainty').click()")
b.wait("return document.getElementById('f-experiment-input_uncertainty-resamples')?.value === '20'", 10)
set_value("f-experiment-input_uncertainty-resamples", "4")
set_value("f-experiment-replications", "10")
b.wait("return document.querySelector('.field.error') === null && !document.querySelector('.status:not(.ok)')", 10)
b.screenshot(f"{out}/41-input-uncertainty.png")
set_value("save-message", "Mill times observed", "input")
b.js("document.getElementById('save').click()")
b.wait("return document.getElementById('pending')?.textContent === 'all changes saved'", 10)
b.js("document.getElementById('run').click()")
b.wait("return document.querySelector('iframe.report')?.contentDocument?.body?.textContent.includes('How much the observed data adds') === true", 300)
time.sleep(1)
b.js("const d = document.querySelector('iframe.report').contentDocument; [...d.querySelectorAll('h2')].find(h => h.textContent.startsWith('How much the observed'))?.scrollIntoView({block: 'start'})")
time.sleep(0.5)
b.screenshot(f"{out}/42-input-uncertainty-report.png")
b.js("document.getElementById('close-run').click()")
# --- The page's own option lists: a click on a <select> opens them, a click picks.
b.go(url + "/modeling?project=iu-line")
b.wait("return document.querySelector('.diagram > svg .object') !== null", 10)
click_in_diagram("server mill")
b.wait("return document.getElementById('f-drawn') !== null", 10)
b.js("document.getElementById('f-drawn').dispatchEvent(new MouseEvent('mousedown', {bubbles: true, button: 0}))")
listed = b.js("""const l = document.querySelector('.select-list'), s = document.getElementById('f-drawn');
  return l && {rows: l.querySelectorAll('[role=option]').length, options: s.options.length,
    current: l.querySelector('.current')?.textContent.slice(1), selected: s.selectedOptions[0].textContent}""")
check(listed and listed["rows"] == listed["options"] and listed["current"] == listed["selected"], f"option list: {listed}")
b.screenshot(f"{out}/43-option-list.png")
other = b.js("const r = [...document.querySelectorAll('.select-list [role=option]:not(.current)')][0]; r.click(); return r.textContent")
b.wait(f"return document.getElementById('f-drawn')?.selectedOptions[0].textContent === {other!r} && !document.querySelector('.select-list')", 10)
b.js("document.getElementById('f-drawn').dispatchEvent(new MouseEvent('mousedown', {bubbles: true, button: 0}))")
b.js("document.dispatchEvent(new KeyboardEvent('keydown', {key: 'Escape', bubbles: true}))")
check(b.js("return document.querySelector('.select-list') === null"), "Escape closes the option list")
# --- Labels in the Modeling diagram (#231): none over another, and no connection's
# over a drawing, and in these templates every one finds a spot.
for template in ["warehouse", "bank-branch", "assembly-line"]:
    from_template(template, f"labels-{template}")
    b.go(url + f"/modeling?project=labels-{template}")
    b.wait("return document.querySelector('.diagram svg text') !== null", 10)
    clashes = b.js("""const boxes = sel => [...document.querySelectorAll(sel)].map(e => ({n: e.textContent || e.dataset.object, b: e.getBBox()}));
      const hit = (a, c) => Math.min(a.x + a.width, c.x + c.width) - Math.max(a.x, c.x) > 0.05 && Math.min(a.y + a.height, c.y + c.height) - Math.max(a.y, c.y) > 0.05;
      const labels = boxes('.diagram svg text'), objects = boxes('.diagram .hit.object');
      const out = [];
      labels.forEach((l, i) => labels.slice(i + 1).forEach(m => { if (hit(l.b, m.b)) out.push(l.n + ' / ' + m.n); }));
      labels.forEach(l => objects.forEach(o => { if (hit(l.b, o.b)) out.push(l.n + ' on ' + o.n); }));
      return out;""")
    check(not clashes, f"{template}: labels clear of each other and of the drawings: {clashes}")
    hidden = b.js("return [...document.querySelectorAll('[data-connection]')].map(e => e.dataset.connection).filter(n => !document.querySelector(`[data-label=\"${n}\"]`))")
    check(not hidden, f"{template}: every connection's label found a spot: {hidden}")
b.screenshot(f"{out}/46-labels.png")
# --- Each definition's editor has a ? to its page of the documentation; the list doesn't.
define("resources")
check(b.js("return document.querySelector('#side-definitions .help-link') === null"), "no ? in the list of definitions")
check(b.js("return document.querySelector('.definition h3 .help-link')?.href") == url + "/docs/definitions/resources/", "the definition's title links to its page")
b.screenshot(f"{out}/44-definitions-help.png")
# --- The animation skips quiet time (#229): the branch opens at 10:00, so at 60×
# it would show an empty branch for ten minutes.
from_fixture("bank-branch", "quiet-bank")
b.go(url + "/modeling?project=quiet-bank")
b.wait("return document.getElementById('run') !== null && typeof setChange === 'function'", 10)
b.js("setChange('experiment.replications', 2)")
b.js("document.getElementById('run').click()")
b.wait("return document.querySelector('iframe.report') !== null", 60)
click_text(".results-bar button", "Animation")
b.wait("return document.querySelector('.animation canvas') !== null", 30)
time.sleep(2)
clock = b.js("return document.querySelector('.overlay .clock').textContent")
hour = int(re.search(r"(\d\d):\d\d:\d\d", clock).group(1))
check(clock.startswith("day 1") and hour >= 9, f"the animation skipped the closed hours: {clock}")
b.screenshot(f"{out}/45-quiet-time.png")
b.js("document.querySelector('.player label.check input').click()")
check(b.js("return localStorage.getItem('animation.skip')") == "off", "skipping can be turned off, and the browser remembers it")
b.js("document.querySelector('.player label.check input').click()")
# --- Formulas suggest what they can read as they're typed, and say what's wrong before
# they're entered. The panel is drawn again after each edit without losing the place in it.
from_template("two-cells", "formula-cells")
b.go(url + "/modeling?project=formula-cells")
b.wait("return document.querySelector('.diagram > svg') !== null", 10)
suggested = "return [...document.querySelectorAll('.suggest-list .suggest-name')].map(x => x.textContent)"
def problem(selector, holds):
    """Whether something holds for `m`, the message under a formula (null when there's none)."""
    return f"const m = document.querySelector({selector!r}).closest('.formula').querySelector('.message'); return {holds}"
def typed(selector):
    return b.js(f"return document.querySelector({selector!r}).value")
click_obj("arrivals")
b.wait("return document.querySelector('[data-set=due]') !== null", 10)
due = "[data-set=due]"
def clear(selector):
    """The field, empty, with the focus."""
    b.click(selector)
    b.js(f"document.querySelector({selector!r}).select()")
    b.keys("Backspace")
clear(due)
b.keys("no")
check(b.js(suggested)[:1] == ["now"], f"suggestions: {b.js(suggested)}")
b.keys("Tab")
check(typed(due) == "now" and b.js("return document.activeElement.dataset.set") == "due", "Tab takes the first suggestion and stays in the field")
check(b.js(suggested) == [], "nothing more to suggest")
b.keys(" + 5 m")
check(b.js(suggested) == ["min", "ms"], f"minutes come before milliseconds: {b.js(suggested)}")
b.keys("Tab", *["Backspace"] * 8)
check(typed(due) == "now", f"back to the clock: {typed(due)}")
b.keys(" + uni", "Tab")
check(typed(due) == "now + uniform(" and "uniform(1 min, 2 min)" in b.js("return document.querySelector('.suggest-usage').textContent"), "a distribution, with how it's written")
b.keys("2 m", "Down", "Down", "Enter")
check(typed(due) == "now + uniform(2 min", f"a unit, picked with the arrows: {typed(due)}")
b.screenshot(f"{out}/47-formula.png")
b.keys(", 4 h) + 4")
b.wait(problem(due, "m !== null && m.textContent.includes(\"can't add a time and a plain number\")"), 10)
check(b.js("return document.getElementById('pending').textContent") == "all changes saved", "said before it's entered: nothing has changed yet")
b.screenshot(f"{out}/48-formula-problem.png")
b.keys(" h")
b.wait(problem(due, "m === null"), 10)
b.keys("Enter")
b.wait("return document.getElementById('pending').textContent === '1 unsaved change'", 10)
check(b.js("return document.activeElement.dataset.set") == "due", "entering it keeps the focus in the field")
# A problem that was entered stays with its field, also after typing and undoing it by hand.
clear(due)
b.keys("now + 4", "Enter")
entered = "return document.querySelector('#sets .message')?.textContent.includes(\"can't add\") && document.querySelector('.formula .message') === null"
b.wait(entered, 10)
b.click(due)
b.js(f"const i = document.querySelector({due!r}); i.setSelectionRange(7, 7)")
b.keys("4", "Backspace", "Tab")
b.wait(entered, 10)
# Only what's wrong is underlined, under the same letters, also when the formula scrolls.
def underlined(selector):
    return b.js(f"""const i = document.querySelector({selector!r}), u = i.closest('.formula').querySelector('.formula-mark u');
        if (!u) return null;
        const c = document.createElement('canvas').getContext('2d'), style = getComputedStyle(i), at = u.getBoundingClientRect();
        c.font = `${{style.fontSize}} ${{style.fontFamily}}`;
        const x = i.getBoundingClientRect().x + parseFloat(style.paddingLeft) + c.measureText(i.value.slice(0, i.value.indexOf(u.textContent))).width - i.scrollLeft;
        return [u.textContent, Math.abs(at.x - x) < 2]""")
clear(due)
b.keys("now + lots * 2")
b.wait(problem(due, "m !== null"), 10)
check(underlined(due) == ["lots", True], f"the wrong part is underlined: {underlined(due)}")
b.screenshot(f"{out}/49-formula-underline.png")
b.keys("Enter")
b.wait("return document.querySelector('#sets .message')?.textContent.includes('lots') && document.querySelector('.formula-mark') !== null", 10)
check(underlined(due) == ["lots", True], f"also once it's entered: {underlined(due)}")
b.keys("0")
check(underlined(due) is None, "until it's typed in again")
clear(due)
b.keys("now + uniform(1 h, 2 h) + uniform(1 h, 2 h) + uniform(1 h, 2 h) + lots * 1 h")
b.wait(problem(due, "m !== null"), 10)
check(b.js(f"return document.querySelector({due!r}).scrollLeft") > 0 and underlined(due) == ["lots", True], f"a long formula: {underlined(due)}")
clear(due)
b.keys("now + 4 h", "Enter")
b.wait("return document.querySelector('#sets .message') === null", 10)
# What each formula can't read isn't suggested.
define("measures")
b.wait("return document.getElementById('f-measures-late-when') !== null", 10)
when = "#f-measures-late-when"
clear(when)
b.keys("ty", "Tab")
check(typed(when) == "type == " and b.js(suggested) == ["bracket", "flange"], f"part types: {b.js(suggested)}")
b.keys("Down", "Enter", " and mill_a.")
check(b.js(suggested) == ["parts", "busy", "free", "capacity", "down"], f"a server's state: {b.js(suggested)}")
b.keys("Escape")
check(b.js(suggested) == [] and b.js("return document.activeElement.id") == when[1:], "Escape closes only the list")
b.keys("pa", "Tab", " > 2", "Tab")
b.wait("return document.getElementById('pending').textContent === '2 unsaved changes'", 10)
check(typed(when) == "type == bracket and mill_a.parts > 2", f"entered: {typed(when)}")
check(b.js("return document.activeElement.id") == "add-measure", f"Tab goes on: {b.js('return document.activeElement.outerHTML')}")
set_value("f-measure-kind-late", "track")
b.wait("return document.getElementById('f-measures-late-track') !== null", 10)
clear("#f-measures-late-track")
b.keys("Down")
listed = b.js(suggested)
check("mill_a" in listed and not {"due", "now", "type", "uniform"} & set(listed), f"a formula over time reads no part, clock or draw: {listed}")
b.keys("Escape")
# A number of the model takes the variables, once there are any.
define("variables")
b.wait("return document.getElementById('add-variable') !== null", 10)
b.js("document.getElementById('add-variable').click()")
b.wait("return document.querySelector('[data-variable=counter_1]') !== null", 10)
set_value("f-variables-counter_1", "2")
click_obj("mill_a")
b.wait("return document.getElementById('f-servers-mill_a-capacity') !== null", 10)
capacity = "#f-servers-mill_a-capacity"
clear(capacity)
b.keys("co")
check(b.js(suggested) == ["counter_1"], f"a capacity reads the variables: {b.js(suggested)}")
b.keys("Tab", " * 1.25")
b.wait(problem(capacity, "m !== null && m.textContent.includes('whole number')"), 10)
b.js(f"document.querySelector({capacity!r}).select()")
b.keys("counter_1 * 2")
# A click on another field enters this one and goes there; what's typed there stays through the check.
b.click("#f-servers-mill_a-changeover")
b.wait("return document.activeElement.id === 'f-servers-mill_a-changeover'", 5)
b.keys("3 m")
time.sleep(1)
check(typed("#f-servers-mill_a-changeover") == "3 m" and typed(capacity) == "counter_1 * 2", "the check leaves the field being typed in alone")
b.keys("in", "Enter")
b.wait("return document.querySelector('#properties .message') === null && document.getElementById('f-servers-mill_a-changeover').value === '3 min'", 10)
# A click straight after typing enters the field and counts, though the page was redrawn between
# the press and the release: in the panel, in the bar on the left and in the diagram.
def type_capacity(value):
    click_obj("mill_a")
    b.wait("return document.getElementById('f-servers-mill_a-capacity') !== null", 10)
    clear(capacity)
    b.keys(value)
has = "return document.getElementById('f-value-added')?.checked"
added = b.js(has)
type_capacity("3")
b.click("#f-value-added")
b.wait(f"{has} === {str(not added).lower()}", 5)
time.sleep(0.5)
check(b.js(has) is not added and typed(capacity) == "3", "one click after typing ticks the box, once")
type_capacity("4")
b.click(".diagram [data-object=mill_b]")
b.wait("return document.querySelector('.panel h3')?.textContent === 'mill_b'", 5)
type_capacity("5")
b.click("#undo")
b.wait(f"return document.querySelector({capacity!r})?.value === '4'", 5)
b.js("if (document.getElementById('side-definitions').hidden) document.getElementById('show-definitions').click()")
type_capacity("6")
b.click("#define-variables")
b.wait("return document.getElementById('add-variable') !== null", 5)
click_obj("mill_a")
b.wait(f"return document.querySelector({capacity!r})?.value === '6'", 5)
print("web UI sessions (Modeling and Simulation): all checks passed")
