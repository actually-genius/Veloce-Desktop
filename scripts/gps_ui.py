"""Check the built React settings in Chromium with a controlled Tauri IPC fixture.

Run npm run build first. Requires Playwright for Python. The separate Rust test
exercises the native provider with a real browser and two real geolocation APIs.
"""

import functools
import http.server
import json
import os
import threading
from pathlib import Path

from playwright.sync_api import expect, sync_playwright


class Assets(http.server.SimpleHTTPRequestHandler):
    def log_message(self, fmt, *args):
        pass


ROOT = Path(__file__).resolve().parents[1]
I18N = json.loads((ROOT / "src/locales.json").read_text(encoding="utf-8"))
IPC = """
window.calls = [];
window.gps = {state:'located',latitude:-33.875,longitude:151.2,port:10110,clients:1,browser:'idle'};
window.__TAURI_INTERNALS__ = {
  metadata: {currentWindow:{label:'main'},currentWebview:{label:'main'}},
  transformCallback:()=>1, unregisterCallback:()=>{},
  invoke:async (cmd,args={})=>{
    if(cmd==='load')return {data:null,platform:'linux',arch:'x86_64',version:'0.3.30',core:true};
    if(cmd==='save')window.saved=args.data.settings;
    if(cmd==='gps_status')return {...window.gps};
    if(cmd==='gps_browser'){
      window.calls.push(args.open);
      window.gps.browser=args.open?'ready':'idle';
      return {...window.gps};
    }
    return false;
  }
};
"""


def exercise(browser, url):
    page = browser.new_page(viewport={"width": 820, "height": 640})
    page.set_default_timeout(5000)
    errors = []
    page.on("pageerror", lambda e: errors.append(str(e)))
    page.add_init_script(IPC)
    page.goto(url)
    page.locator("nav button").nth(5).click()
    lang_select = page.locator(".prefs select").first
    block = page.locator(".prefs .options").filter(has=page.locator("h3", has_text="GPS"))
    switch = block.get_by_role("checkbox")
    expect(switch).not_to_be_checked()
    switch.check()
    page.wait_for_function("window.saved?.gpsSpoofing === true")
    expect(block.locator(".gpsFix")).to_contain_text("-33.87500, 151.20000")
    expect(block).to_contain_text("127.0.0.1:10110")
    for lang in ["en", "fa", "ar", "zh", "ru", "de", "tr"]:
        lang_select.select_option(lang)
        expect(page.locator("html")).to_have_attribute("lang", lang)
        expect(page.locator("html")).to_have_attribute("dir", "rtl" if lang in ("fa", "ar") else "ltr")
        t = I18N.get(lang, {})
        start = t.get("Open GPS browser", "Open GPS browser")
        stop = t.get("Close GPS browser", "Close GPS browser")
        block.get_by_role("button", name=start).click()
        expect(block.locator(".gpsConfirmed")).to_be_visible()
        assert block.evaluate("(el)=>el.scrollWidth <= el.clientWidth + 1")
        block.get_by_role("button", name=stop).click()
        expect(block.get_by_role("button", name=start)).to_be_visible()
        print(f"{lang} layout and browser commands passed")
    assert page.evaluate("window.calls") == [True, False] * 7
    lang_select.select_option("en")
    for state, text in [("missing", "Retry exit lookup"), ("proxy", "paused in proxy modes"),
                        ("disconnected", "Connect in VPN"), ("waiting", "Waiting for VPN")]:
        page.evaluate("s=>window.gps={state:s}", state)
        expect(block).to_contain_text(text)
        expect(block.locator(".gpsFix")).to_have_count(0)
    switch.uncheck()
    page.wait_for_function("window.saved?.gpsSpoofing === false")
    switch.check()
    page.locator("nav button").nth(3).click()
    page.get_by_role("button", name="Reset to default", exact=True).click()
    page.locator("button.danger").filter(has_text="Reset to default").click()
    page.locator("nav button").nth(5).click()
    expect(switch).not_to_be_checked()
    assert not errors, errors
    page.close()
    print("Default, missing fix, proxy, disconnect, waiting, off and Routing reset passed")


if __name__ == "__main__":
    assets = functools.partial(Assets, directory=str(ROOT / "dist"))
    with http.server.ThreadingHTTPServer(("127.0.0.1", 0), assets) as server, sync_playwright() as pw:
        threading.Thread(target=server.serve_forever, daemon=True).start()
        browser = pw.chromium.launch(executable_path=os.getenv("VELOCE_GPS_TEST_BROWSER"), headless=True)
        try:
            exercise(browser, f"http://127.0.0.1:{server.server_port}")
        finally:
            browser.close()
            server.shutdown()
