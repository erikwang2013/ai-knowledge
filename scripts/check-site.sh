#!/usr/bin/env bash
# 静态站点发布前校验：本地链接、meta 一致性、sitemap / 搜索索引、禁用的规划内容。
set -euo pipefail
cd "$(dirname "$0")/.."

if [[ ! -d site ]]; then
  if [[ "${AK_ALLOW_NO_SITE:-0}" == "1" ]]; then
    echo "site/ 不存在，已按 AK_ALLOW_NO_SITE=1 跳过静态站点检查"
    exit 0
  fi
  echo "site/ 不存在（main 分支不包含该目录；确需跳过请设置 AK_ALLOW_NO_SITE=1）" >&2
  exit 1
fi

python3 - <<'PY'
import json
import re
import sys
import xml.etree.ElementTree as ET
from html.parser import HTMLParser
from pathlib import Path

root = Path("site")
errors = []
VOID = {"meta", "link", "img", "br", "hr", "input", "source", "area", "base", "col", "embed", "param", "track", "wbr"}


def attr(s: str, pattern: str):
    m = re.search(pattern, s, re.S)
    return m.group(1).strip() if m else None


class Balance(HTMLParser):
    def __init__(self):
        super().__init__()
        self.stack = []
        self.errors = []

    def handle_starttag(self, tag, attrs):
        if tag not in VOID:
            self.stack.append(tag)

    def handle_endtag(self, tag):
        if tag in VOID:
            return
        if not self.stack or self.stack[-1] != tag:
            if tag in self.stack:
                while self.stack and self.stack[-1] != tag:
                    self.errors.append(f"unclosed <{self.stack.pop()}>")
                if self.stack:
                    self.stack.pop()
            else:
                self.errors.append(f"stray </{tag}>")
        else:
            self.stack.pop()


pages = sorted(p for p in root.rglob("*.html") if p.is_file())
for p in pages:
    s = p.read_text(encoding="utf-8")
    balance = Balance()
    balance.feed(s)
    for e in balance.errors + [f"unclosed <{t}>" for t in balance.stack]:
        errors.append(f"{p}: HTML 标签不平衡: {e}")

    title = attr(s, r"<title>(.*?)</title>")
    desc = attr(s, r'<meta name="description" content="(.*?)">')
    for label, pat, expected in [
        ("og:title", r'<meta property="og:title" content="(.*?)">', title),
        ("og:description", r'<meta property="og:description" content="(.*?)">', desc),
        ("twitter:title", r'<meta name="twitter:title" content="(.*?)">', title),
        ("twitter:description", r'<meta name="twitter:description" content="(.*?)">', desc),
    ]:
        got = attr(s, pat)
        if not got or got != expected:
            errors.append(f"{p}: {label} 与 title/description 不一致")

    for m in re.finditer(r'(?:href|src)="([^"]+)"', s):
        u = m.group(1)
        if u.startswith(("http://", "https://", "mailto:", "#", "//")):
            continue
        raw = u.split("#")[0].split("?")[0]
        if not raw:
            continue
        if raw.startswith("/ai-knowledge/"):
            target = root / raw[len("/ai-knowledge/"):]
        else:
            target = (p.parent / raw).resolve()
        if not target.exists():
            errors.append(f"{p}: 本地资源不存在: {u}")

    for bad in ["features.html", "plan/development-plan", "功能迭代", "开发任务清单", "开发功能规划", "规划任务", "里程碑", "plan/tasks", "plan/modules"]:
        if bad in s:
            errors.append(f"{p}: 含有已移除/禁用的内容: {bad}")

    # 英文页面内链必须留在 en/ 下；语言切换（hreflang=zh-CN）除外。
    if p.parent.name == "en":
        en_dir = (root / "en").resolve()
        for tag in re.findall(r"<a\b[^>]*>", s):
            if 'hreflang="zh-CN"' in tag:
                continue
            m = re.search(r'href="([^"]+)"', tag)
            if not m:
                continue
            u = m.group(1)
            if u.startswith(("http://", "https://", "mailto:", "#", "//")):
                continue
            raw = u.split("#")[0].split("?")[0]
            if not raw:
                continue
            target = ((root / raw[len("/ai-knowledge/"):]) if raw.startswith("/ai-knowledge/") else (p.parent / raw)).resolve()
            if en_dir not in target.parents:
                errors.append(f"{p}: 英文页链接指向 en/ 之外: {u}")

# search-index.json
idx_path = root / "search-index.json"
index_urls = set()
try:
    data = json.loads(idx_path.read_text(encoding="utf-8"))
    assert isinstance(data, list) and data
    for i, e in enumerate(data):
        for key in ("lang", "page", "url", "title", "text"):
            if not isinstance(e.get(key), str) or not e[key]:
                errors.append(f"search-index.json[{i}] 缺少 {key}")
        url = e.get("url", "")
        index_urls.add(url)
        if not (root / url).exists():
            errors.append(f"search-index.json[{i}] 指向不存在的页面: {url}")
        if e.get("lang") == "en" and not url.startswith("en/"):
            errors.append(f"search-index.json[{i}] 英文条目 url 不以 en/ 开头: {url}")
        if e.get("lang") == "zh" and url.startswith("en/"):
            errors.append(f"search-index.json[{i}] 中文条目 url 指向 en/: {url}")
        for bad in ("features.html", "plan/", "功能迭代", "规划任务"):
            if bad in e.get("text", "") or bad in e.get("title", ""):
                errors.append(f"search-index.json[{i}] 含有已移除内容: {bad}")
except Exception as e:  # noqa: BLE001
    errors.append(f"search-index.json 解析失败: {e}")

# sitemap
sitemap_urls = set()
try:
    tree = ET.parse(root / "sitemap.xml")
    ns = {"sm": "http://www.sitemaps.org/schemas/sitemap/0.9"}
    for loc in tree.findall(".//sm:loc", ns):
        u = (loc.text or "").strip()
        prefix = "https://package.erik.xyz/ai-knowledge/"
        if not u.startswith(prefix):
            errors.append(f"sitemap.xml URL 前缀异常: {u}")
            continue
        rel = u[len(prefix):]
        rel_path = "index.html" if rel == "" else ("en/index.html" if rel == "en/" else rel)
        sitemap_urls.add(rel_path)
        target = root / rel_path
        if not target.exists():
            errors.append(f"sitemap.xml 指向不存在的页面: {u}")
except Exception as e:  # noqa: BLE001
    errors.append(f"sitemap.xml 解析失败: {e}")

# 覆盖率：除 404.html 外每个 HTML 页面都必须出现在 sitemap 与搜索索引中
required_pages = {p.relative_to(root).as_posix() for p in pages if p.name != "404.html"}
for miss in sorted(required_pages - sitemap_urls):
    errors.append(f"页面未出现在 sitemap.xml: {miss}")
for miss in sorted(required_pages - index_urls):
    errors.append(f"页面未出现在 search-index.json: {miss}")

if errors:
    print("静态站点检查失败：", file=sys.stderr)
    for e in errors:
        print(" -", e, file=sys.stderr)
    sys.exit(1)
print(f"静态站点检查通过：{len(pages)} 个页面，{len(data)} 条搜索索引")
PY
