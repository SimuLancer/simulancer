"""Signs in and out in Firefox (Marionette): the first account, with the code
from the server's log; an administrator adding people; a project opened to
someone, one page at a time; and contrast on these pages in every theme.

Usage: test_login.py <server url> <marionette port> <screenshot dir> <server log>
Run by tests/ui/run.sh, which starts a server with accounts (`--login always`)
on a new data folder, and Firefox.
"""
import os, re, sys, time
from marionette import Browser

url, port, out, log = sys.argv[1].rstrip("/"), int(sys.argv[2]), sys.argv[3], sys.argv[4]
os.makedirs(out, exist_ok=True)
CHECK = open(os.path.join(os.path.dirname(__file__), "contrast.js")).read()


def check(condition, what):
    if not condition:
        raise AssertionError(what)


def fill(**fields):
    for id, value in fields.items():
        b.js(f"document.getElementById({id.replace('_', '-')!r}).value = {value!r}")


def press(selector):
    b.js(f"document.querySelector({selector!r}).click()")


def text(selector):
    return b.js(f"return document.querySelector({selector!r})?.textContent || ''")


def at(path):
    b.wait(f"return location.pathname + location.search === {path!r} && document.readyState === 'complete'", 10)


def sign_in(name, password):
    b.wait("return document.getElementById('name') !== null", 10)
    fill(name=name, password=password)
    press("#go")


def sign_out():
    b.wait("return document.getElementById('account-button') !== null", 10)
    b.click("#account-button")
    b.wait("return document.getElementById('account-menu').matches(':popover-open')", 5)
    press("#sign-out")
    b.wait("return location.pathname === '/login'", 10)


for _ in range(50):
    code = re.search(r"with the code (\S+)", open(log).read())
    if code:
        break
    time.sleep(0.2)

b = Browser(port)
b.call("WebDriver:SetWindowRect", {"width": 1400, "height": 950})

# --- The first account. ---------------------------------------------------------
b.go(url + "/documentation?project=two-cells")
at("/login?next=documentation%3Fproject%3Dtwo-cells")
b.wait("return document.getElementById('code') !== null", 10)
check(b.js("return document.activeElement.id") == "code", "the code is the first thing to type")
check("server's log" in text("#login"), "the page says where the code is")
b.screenshot(f"{out}/login-1-first-account.png")
fill(code=code[1], name="ana", password="correct horse", again="correct house")
press("#go")
b.wait("return document.querySelector('#problem [role=alert]') !== null", 5)
check("aren't the same" in text("#problem"), "a mistyped password is noticed")
check(b.js("return document.getElementById('code').value") == code[1], "what was typed stays")
fill(again="correct horse")
press("#go")
at("/documentation?project=two-cells")

# --- An administrator adds someone. --------------------------------------------
b.go(url + "/")
b.wait("return document.querySelector('.creating') !== null && document.getElementById('account-button') !== null", 10)
b.click("#account-button")
b.wait("return document.getElementById('account-menu').matches(':popover-open')", 5)
check("ana" in text("#account-menu") and "Administrator" in text("#account-menu"), "the menu says who's signed in")
b.screenshot(f"{out}/login-2-menu.png")
b.keys("Escape")
check(not b.js("return document.getElementById('account-menu').matches(':popover-open')"), "Escape closes the menu")
press("#account-menu a")
at("/account")
b.wait("return document.getElementById('add-account') !== null", 10)
fill(new_name="bob")
press("#add-account")
b.wait("return document.getElementById('given') !== null", 10)
password = text("#given code")
check(re.fullmatch(r"(\w{4}-){3}\w{4}", password), f"a password for bob: {password}")
check(b.js("return document.querySelector('[data-account=bob] select').value") == "user", "bob is a user")
b.screenshot(f"{out}/login-3-accounts.png")
press("[data-account=ana] button")
press("[data-account=ana] .danger")
b.wait("return document.querySelector('#account [role=alert]') !== null", 10)
check("only administrator" in text("#account [role=alert]"), "the last administrator stays")

# --- She makes a project, and opens its Simulation page to bob. -----------------
def share(**pages):
    b.go(url + "/")
    b.wait("return document.querySelector('[data-project=two-cells] .more') !== null", 10)
    press("[data-project=two-cells] .more")
    press("[data-action=share]")
    b.wait("return document.querySelector('[data-person=bob]') !== null", 10)
    for page, on in pages.items():
        b.js(f"const i = document.getElementById('share-{page}-bob'); if (i.checked !== {str(on).lower()}) i.click()")


b.js("return fetch('api/v1/projects', {method: 'POST', headers: {'content-type': 'application/json'}, body: JSON.stringify({id: 'two-cells', template: 'two-cells'})}).then(r => r.status)")
share(simulation=True)
check(b.js("return document.getElementById('share-owner').value") == "ana", "whoever made it owns it")
b.screenshot(f"{out}/login-5-access.png")
press("#save-sharing")
b.wait("return document.getElementById('notice').textContent.includes('Saved who has access')", 10)
sign_out()

# --- Bob signs in. ---------------------------------------------------------
sign_in("bob", "not the password")
b.wait("return document.querySelector('#problem [role=alert]') !== null", 10)
check("wrong name or password" in text("#problem"), "a wrong password")
b.screenshot(f"{out}/login-4-sign-in.png")
sign_in("bob", password)
at("/")
b.wait("return document.getElementById('account-button') !== null", 10)
b.wait("return document.querySelector('[data-project=two-cells]') !== null", 10)
doors = "return [...document.querySelectorAll('[data-project=two-cells] a')].map(a => a.getAttribute('href').split('?')[0])"
check(b.js(doors) == ["simulation", "documentation"], f"bob simulates and reads: {b.js(doors)}")
check(b.js("return document.querySelector('[data-project=two-cells] .more')") is None, "and manages nothing")
check(b.js("return document.getElementById('new-project')") is not None, "bob makes projects of his own")
b.go(url + "/simulation?project=two-cells")
b.wait("return document.getElementById('project-name').textContent === 'Two cells'", 10)
check(b.js("return document.getElementById('to-modeling').hidden && !document.getElementById('to-simulation').hidden"), "only the pages he opens are in the bar")
b.go(url + "/documentation?project=two-cells")
b.wait("return document.getElementById('project-name').textContent === 'Two cells'", 10)
check("Edit" not in b.js("return [...document.querySelectorAll('main button')].map(x => x.textContent.trim())"), "he reads the documentation, and doesn't edit it")
b.go(url + "/modeling?project=two-cells")
check("don't have access to its Modeling page" in text("body"), f"the Modeling page is closed: {text('body')}")
b.go(url + "/account")
b.wait("return document.getElementById('current') !== null", 10)
check(b.js("return document.getElementById('add-account')") is None, "nor manages accounts")
fill(current=password, new="battery staple", again="battery staple")
press("#change-password")
b.wait("return document.querySelector('#account [role=status]')?.textContent === 'Password changed.'", 10)
sign_out()

# --- Where the sign-in page goes on to: never another site. ---------------------
for next in ["https://evil.example/", "//evil.example/", "/\\\\evil.example", "javascript:alert(1)", "login"]:
    b.go(url + "/login")
    b.wait("return document.getElementById('name') !== null", 10)
    b.js(f"history.replaceState(null, '', 'login?next=' + encodeURIComponent({next!r}))")
    check(b.js("return next()") == url + "/", f"next={next} goes to the projects")

# --- Contrast. ---------------------------------------------------------------------
failures = []
for theme in ["wizard", "dragoon", "ranger", "paladin", "monk", "necromancer"]:
    for mode in ["light", "dark"]:
        b.js(f"localStorage.setItem('simulancer.theme', {theme!r}); localStorage.setItem('simulancer.mode', {mode!r})")
        b.go(url + "/login")
        b.wait("return document.getElementById('name') !== null", 10)
        b.js("fail('wrong name or password')")
        failures += [f"{theme}/{mode}/login: {f}" for f in b.js(CHECK)]
sign_in("ana", "correct horse")
at("/")
# Modeling instead of Simulation: the other way around.
share(modeling=True, simulation=False)
press("#save-sharing")
b.wait("return document.getElementById('notice').textContent.includes('Saved who has access')", 10)
sign_out()
sign_in("bob", "battery staple")
at("/")
b.wait("return document.querySelector('[data-project=two-cells]') !== null", 10)
check(b.js(doors) == ["modeling", "documentation"], f"bob builds and reads: {b.js(doors)}")
press("[data-project=two-cells] .more")
menu = b.js("return [...document.querySelectorAll('.menu button')].map(x => x.dataset.action)")
check(menu == ["rename"], f"what's left of the menu: {menu}")
b.go(url + "/modeling?project=two-cells")
b.wait("return document.querySelector('.diagram .object') !== null", 10)
check(b.js("return document.getElementById('to-simulation').hidden"), "no way to the Simulation page")
sign_out()
sign_in("ana", "correct horse")
at("/")
for theme in ["wizard", "dragoon", "ranger", "paladin", "monk", "necromancer"]:
    for mode in ["light", "dark"]:
        b.js(f"localStorage.setItem('simulancer.theme', {theme!r}); localStorage.setItem('simulancer.mode', {mode!r})")
        b.go(url + "/account")
        b.wait("return document.getElementById('add-account') !== null", 10)
        press("[data-account=bob] button:last-child")
        press("#account-button")
        failures += [f"{theme}/{mode}/account: {f}" for f in b.js(CHECK)]
        share()
        failures += [f"{theme}/{mode}/access: {f}" for f in b.js(CHECK)]
check(not failures, "contrast:\n  " + "\n  ".join(failures))
b.js("localStorage.clear()")
print("signing in: all checks passed")
