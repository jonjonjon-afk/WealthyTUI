#!/usr/bin/env python3
"""we_cookie.py - find, store and check your Wealthy Exile login cookie.

It NEVER prints cookie values. It only reads cookies for wealthyexile.com, and only
writes to the file you choose (created with permissions 600).

Typical use:
  python3 scripts/we_cookie.py                      # list cookie names/expiry found in your browsers
  python3 scripts/we_cookie.py --write              # Firefox/Zen: save them to the default file
  python3 scripts/we_cookie.py --paste              # any browser: paste the Cookie header (hidden)
  xclip -o | python3 scripts/we_cookie.py --from-curl   # any browser: "Copy as cURL" then pipe
  python3 scripts/we_cookie.py --check              # test the saved cookie against the site (GET only)
"""
import argparse
import getpass
import glob
import os
import re
import shutil
import sqlite3
import sys
import tempfile
import urllib.error
import urllib.request
from datetime import datetime, timezone

HOST = "wealthyexile.com"
UA = "wealthytui-cookie-helper/0.1"


def default_path():
    base = os.environ.get("XDG_CONFIG_HOME") or os.path.expanduser("~/.config")
    return os.path.join(base, "wealthytui", "wealthy-exile.cookie")


def host_matches(host):
    h = host.lstrip(".").lower()
    return h == HOST or h.endswith("." + HOST)


def firefox_dbs():
    home = os.path.expanduser("~")
    pats = [
        "~/.mozilla/firefox/*/cookies.sqlite",
        "~/snap/firefox/common/.mozilla/firefox/*/cookies.sqlite",
        "~/.var/app/org.mozilla.firefox/.mozilla/firefox/*/cookies.sqlite",
        "~/.librewolf/*/cookies.sqlite",
        "~/.zen/*/cookies.sqlite",
    ]
    out = []
    for p in pats:
        out += glob.glob(os.path.expanduser(p.replace("~", home)))
    return out


def chrome_dbs():
    home = os.path.expanduser("~")
    bases = ["google-chrome", "chromium", "BraveSoftware/Brave-Browser", "vivaldi", "microsoft-edge"]
    out = []
    for b in bases:
        root = os.path.join(os.environ.get("XDG_CONFIG_HOME") or os.path.join(home, ".config"), b)
        out += glob.glob(os.path.join(root, "*", "Cookies"))
        out += glob.glob(os.path.join(root, "*", "Network", "Cookies"))
    out += glob.glob(os.path.join(home, "snap", "chromium", "common", "chromium", "*", "Network", "Cookies"))
    return out


def _copy_db(path):
    tmp = tempfile.mkdtemp(prefix="we-cookie-")
    os.chmod(tmp, 0o700)
    dst = os.path.join(tmp, "db.sqlite")
    shutil.copy2(path, dst)
    for ext in ("-wal", "-shm"):
        if os.path.exists(path + ext):
            shutil.copy2(path + ext, dst + ext)
    return tmp, dst


def _expiry(ts):
    if not ts:
        return None
    return datetime.fromtimestamp(ts, tz=timezone.utc)


def read_firefox(path):
    tmp, dst = _copy_db(path)
    try:
        con = sqlite3.connect(dst)
        rows = con.execute(
            "SELECT name, value, host, expiry, isHttpOnly, isSecure FROM moz_cookies"
        ).fetchall()
        con.close()
    finally:
        shutil.rmtree(tmp, ignore_errors=True)
    out = []
    for name, value, host, expiry, httponly, secure in rows:
        if not host_matches(host):
            continue
        if expiry and expiry > 10**11:  # newer Firefox stores milliseconds
            expiry = expiry / 1000
        out.append(dict(browser="Firefox", name=name, value=value or None, host=host,
                        expires=_expiry(expiry), httponly=bool(httponly), secure=bool(secure)))
    return out


def read_chrome(path):
    tmp, dst = _copy_db(path)
    try:
        con = sqlite3.connect(dst)
        rows = con.execute(
            "SELECT name, value, host_key, expires_utc, is_httponly, is_secure FROM cookies"
        ).fetchall()
        con.close()
    finally:
        shutil.rmtree(tmp, ignore_errors=True)
    out = []
    for name, value, host, exp, httponly, secure in rows:
        if not host_matches(host):
            continue
        ts = (exp / 1_000_000 - 11644473600) if exp else None
        out.append(dict(browser="Chrome-family", name=name, value=value or None, host=host,
                        expires=_expiry(ts), httponly=bool(httponly), secure=bool(secure)))
    return out


def find_cookies():
    found, errors = [], []
    for p in firefox_dbs():
        try:
            found += [dict(c, source=p) for c in read_firefox(p)]
        except Exception as e:  # noqa: BLE001
            errors.append(f"{p}: {type(e).__name__}")
    for p in chrome_dbs():
        try:
            found += [dict(c, source=p) for c in read_chrome(p)]
        except Exception as e:  # noqa: BLE001
            errors.append(f"{p}: {type(e).__name__}")
    return found, errors


def write_secret(path, text, force):
    d = os.path.dirname(path)
    if d:
        os.makedirs(d, mode=0o700, exist_ok=True)
    flags = os.O_WRONLY | os.O_CREAT | (os.O_TRUNC if force else os.O_EXCL)
    try:
        fd = os.open(path, flags, 0o600)
    except FileExistsError:
        sys.exit(f"error: {path} already exists (use --force to overwrite)")
    with os.fdopen(fd, "w") as f:
        f.write(text.strip() + "\n")
    os.chmod(path, 0o600)


def normalise_header(s):
    s = s.strip().strip("'\"")
    s = re.sub(r"^cookie:\s*", "", s, flags=re.I)
    if "=" not in s:
        sys.exit("error: that does not look like a Cookie header (expected name=value; name2=value2)")
    return s


def from_curl(text):
    m = re.search(r"""-H\s+(['"])\s*cookie:\s*(.+?)\1""", text, re.I | re.S)
    if m:
        return normalise_header(m.group(2))
    m = re.search(r"""(?:-b|--cookie)\s+(['"])(.+?)\1""", text, re.S)
    if m:
        return normalise_header(m.group(2))
    sys.exit("error: no cookie found in the cURL text (looked for -H 'cookie: ...' and -b '...')")


class NoRedirect(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, *a, **k):
        return None


def check(path, url):
    try:
        header = open(path).read().strip()
    except FileNotFoundError:
        sys.exit(f"error: {path} not found; save the cookie first")
    mode = os.stat(path).st_mode & 0o077
    if mode:
        print(f"warning: {path} is readable by others (chmod 600 it)")
    req = urllib.request.Request(url, headers={"Cookie": header, "User-Agent": UA, "Accept": "text/html"})
    opener = urllib.request.build_opener(NoRedirect)
    try:
        r = opener.open(req, timeout=20)
        code, loc = r.status, r.headers.get("location", "")
        r.close()
    except urllib.error.HTTPError as e:
        code, loc = e.code, e.headers.get("location", "")
    except Exception as e:  # noqa: BLE001
        sys.exit(f"error: request failed ({type(e).__name__}); check your network")
    print(f"HTTP {code}" + (f"  location: {loc}" if loc else ""))
    if code == 200:
        print("RESULT: the site answered 200 with your cookie (looks logged in).")
    elif 300 <= code < 400 and "login" in loc:
        print("RESULT: EXPIRED or wrong cookie (redirected to the login page). Log in again in the browser and re-save.")
    elif code in (401, 403):
        print("RESULT: rejected (401/403). Cookie wrong or expired.")
    else:
        print("RESULT: unexpected status; paste this line (not the cookie) to your agent.")


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--write", action="store_true", help="save cookies found in Firefox/Zen to the file")
    ap.add_argument("--paste", action="store_true", help="paste a Cookie header (hidden) and save it")
    ap.add_argument("--from-curl", action="store_true", help="read a 'Copy as cURL' command from stdin and save its cookie")
    ap.add_argument("--check", action="store_true", help="GET the stash page with the saved cookie and report")
    ap.add_argument("--only", help="comma-separated cookie names to keep when using --write")
    ap.add_argument("--file", default=default_path(), help="cookie file (default: %(default)s)")
    ap.add_argument("--force", action="store_true", help="overwrite an existing file")
    ap.add_argument("--url", default="https://wealthyexile.com/stash", help=argparse.SUPPRESS)
    a = ap.parse_args()

    if a.check:
        return check(a.file, a.url)
    if a.paste:
        write_secret(a.file, normalise_header(getpass.getpass("Paste the Cookie header value (hidden): ")), a.force)
        print(f"saved to {a.file} (permissions 600). Next: python3 scripts/we_cookie.py --check")
        return
    if a.from_curl:
        write_secret(a.file, from_curl(sys.stdin.read()), a.force)
        print(f"saved to {a.file} (permissions 600). Next: python3 scripts/we_cookie.py --check")
        return

    found, errors = find_cookies()
    if not found:
        print("No wealthyexile.com cookies found in Firefox/Zen/Chrome-family profiles.")
        print("Log in at https://wealthyexile.com/stash in your browser (close it afterwards if it is Chrome),")
        print("or use --paste / --from-curl. Session-only cookies are not stored on disk.")
        for e in errors:
            print("  skipped:", e)
        sys.exit(1)

    print(f"{'browser':14} {'name':34} {'expires':22} httponly secure  value")
    now = datetime.now(timezone.utc)
    for c in found:
        if c["expires"]:
            days = (c["expires"] - now).days
            exp = f"{c['expires']:%Y-%m-%d} ({days}d)"
        else:
            exp = "session"
        val = "readable" if c["value"] else "encrypted"
        print(f"{c['browser']:14} {c['name'][:34]:34} {exp:22} {str(c['httponly']):8} {str(c['secure']):7} {val}")

    if a.write:
        keep = [c for c in found if c["value"] and c["browser"] == "Firefox"]
        if a.only:
            want = {n.strip() for n in a.only.split(",")}
            keep = [c for c in keep if c["name"] in want]
        if not keep:
            sys.exit("\nerror: no readable cookie values (Chrome-family values are encrypted). Use --paste or --from-curl.")
        header = "; ".join(f"{c['name']}={c['value']}" for c in keep)
        write_secret(a.file, header, a.force)
        print(f"\nsaved {len(keep)} cookie(s) to {a.file} (permissions 600). Values were not printed.")
        print("Next: python3 scripts/we_cookie.py --check")
    else:
        print("\nValues are never printed. To save them: --write (Firefox/Zen), or --paste / --from-curl (any browser).")


if __name__ == "__main__":
    main()
