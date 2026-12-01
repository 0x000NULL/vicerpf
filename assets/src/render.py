# /// script
# requires-python = ">=3.11"
# dependencies = ["playwright>=1.48", "pillow>=10"]
# ///
"""Renders assets/social-preview.png (1280x640, GitHub's social preview size) from card.html.

    uv run assets/src/render.py

Uses the installed Google Chrome (channel="chrome"); no browser download.
"""
from pathlib import Path

from PIL import Image
from playwright.sync_api import sync_playwright

SRC = Path(__file__).resolve().parent
OUT = SRC.parent / "social-preview.png"

with sync_playwright() as p:
    browser = p.chromium.launch(channel="chrome")
    page = browser.new_page(viewport={"width": 1280, "height": 640})
    page.goto((SRC / "card.html").as_uri())
    page.screenshot(path=str(OUT))
    browser.close()

# Flat colours: a 256-colour palette keeps it small (GitHub wants under 1 MB).
Image.open(OUT).quantize(colors=256, method=Image.Quantize.MEDIANCUT).save(OUT, optimize=True)
print(f"wrote {OUT} ({OUT.stat().st_size // 1024} KB)")
