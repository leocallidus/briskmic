#!/usr/bin/env python3
"""Anonymous HTTP smoke checks for a published GitHub Pages site (no tokens, stdlib only)."""
from __future__ import annotations

import hashlib
import os
import re
import sys
import tempfile
import urllib.error
import urllib.parse
import urllib.request

TIMEOUT = 30
UA = "briskmic-pages-smoke/1.0"


def fetch(url: str, limit: int = 128 * 1024 * 1024) -> tuple[int, bytes, dict[str, str]]:
    req = urllib.request.Request(url, headers={"User-Agent": UA, "Accept": "*/*"})
    try:
        with urllib.request.urlopen(req, timeout=TIMEOUT) as response:
            data = response.read(limit + 1)
            if len(data) > limit:
                raise RuntimeError(f"слишком большой ответ: {url}")
            headers = {key.lower(): value for key, value in response.headers.items()}
            return response.status, data, headers
    except urllib.error.HTTPError as error:
        return error.code, error.read(1024 * 64), {}


def main() -> int:
    if len(sys.argv) != 2:
        print("usage: smoke-public.py <site-url>", file=sys.stderr)
        return 2
    site_url = sys.argv[1].rstrip("/") + "/"
    local_test = os.environ.get("SMOKE_TEST_LOCAL") == "1"
    if not site_url.startswith("https://") and not (local_test and re.match(r"^http://127\.0\.0\.1(?::\d+)?/", site_url)):
        print(f"Ожидался HTTPS-адрес: {site_url}", file=sys.stderr)
        return 2
    required = [
        "",
        "changelog/",
        "credits/",
        "docs/",
        "docs/quick-start.html",
        "docs/install/arch.html",
        "docs/install/deb.html",
        "docs/install/rpm.html",
        "docs/install/appimage.html",
        "docs/install/android.html",
        "docs/search-index.json",
    ]
    errors: list[str] = []
    home_html = ""
    for route in required:
        url = site_url + route
        status, body, _ = fetch(url)
        print(f"{status} {url} ({len(body)} байт)")
        if status != 200:
            errors.append(f"{route}: HTTP {status}")
            continue
        if route == "":
            home_html = body.decode("utf-8", "replace")
    missing_url = site_url + "docs/missing-page-for-check.html"
    status, _, _ = fetch(missing_url)
    print(f"{status} {missing_url}")
    if status != 404:
        errors.append(f"неизвестная глава вернула HTTP {status} вместо 404")

    if home_html:
        if not local_test and ("Демонстрационные данные" in home_html or "briskmic-fixture" in home_html):
            errors.append("на публичной главной обнаружены тестовые данные")
        if "<title>" not in home_html or 'lang="ru"' not in home_html:
            errors.append("на главной отсутствует lang/title")
        rows = re.findall(r'<article class="package-row" id="([a-z]+)" data-package="[a-z]+" data-state="([a-z]+)">(.*?)</article>', home_html, re.S)
        print(f"строк форматов на главной: {len(rows)}")
        if len(rows) != 4:
            errors.append("на главной не четыре строки форматов")
        with tempfile.TemporaryDirectory() as tmp:
            for kind, state, row in rows:
                if state != "ready":
                    if 'class="btn-download"' in row:
                        errors.append(f"{kind}: у недоступного формата есть кнопка скачивания")
                    continue
                if local_test:
                    print(f"локальная проверка: скачивание {kind} пропущено (SMOKE_TEST_LOCAL=1)")
                    continue
                href = re.search(r'<a[^>]*class="btn-download"[^>]*href="([^"]+)"', row)
                sha_match = re.search(r'id="sha-[a-z]+"[^>]*>([0-9a-f]{64})<', row)
                name_match = re.search(r'id="filename-[a-z]+"[^>]*>([^<]+)<', row)
                bytes_match = re.search(r'(\d[\d\s\u00a0]*) байт', row)
                if not (href and sha_match and name_match and bytes_match):
                    errors.append(f"{kind}: не удалось разобрать ссылку, имя, размер и сумму")
                    continue
                url = href.group(1)
                expected_sha = sha_match.group(1)
                expected_name = name_match.group(1)
                expected_bytes = int(re.sub(r"\D", "", bytes_match.group(1)))
                parsed = urllib.parse.urlparse(url)
                if parsed.scheme != "https" or parsed.netloc != "github.com":
                    errors.append(f"{kind}: ссылка не ведёт напрямую на github.com: {url}")
                    continue
                if os.path.basename(parsed.path) != expected_name:
                    errors.append(f"{kind}: имя в URL не совпадает с именем файла")
                print(f"загрузка {kind}: {url}")
                req = urllib.request.Request(url, headers={"User-Agent": UA})
                try:
                    with urllib.request.urlopen(req, timeout=180) as response:
                        final_url = response.geturl()
                        content_type = response.headers.get("Content-Type", "")
                        if response.status != 200:
                            errors.append(f"{kind}: HTTP {response.status}")
                            continue
                        if "text/html" in content_type.lower():
                            errors.append(f"{kind}: вместо файла получена HTML-страница")
                            continue
                        digest = hashlib.sha256()
                        total = 0
                        path = os.path.join(tmp, kind)
                        with open(path, "wb") as fh:
                            while True:
                                chunk = response.read(1024 * 1024)
                                if not chunk:
                                    break
                                total += len(chunk)
                                digest.update(chunk)
                                fh.write(chunk)
                        final_name = os.path.basename(urllib.parse.urlparse(final_url).path)
                        disposition = response.headers.get("Content-Disposition", "")
                        print(f"  получено {total} байт, SHA-256 {digest.hexdigest()}, имя {final_name}, тип {content_type}")
                        if total != expected_bytes:
                            errors.append(f"{kind}: размер {total} != {expected_bytes}")
                        if digest.hexdigest() != expected_sha:
                            errors.append(f"{kind}: SHA-256 не совпала")
                        if final_name != expected_name and expected_name not in disposition:
                            errors.append(f"{kind}: имя файла {final_name} / {disposition!r} != {expected_name}")
                except Exception as error:  # noqa: BLE001
                    errors.append(f"{kind}: ошибка анонимного скачивания: {error}")

    if errors:
        print("\nОШИБКИ:", file=sys.stderr)
        for error in errors:
            print(f"  - {error}", file=sys.stderr)
        return 1
    print("\nSMOKE OK")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
