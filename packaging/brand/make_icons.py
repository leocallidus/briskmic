#!/usr/bin/env python3
"""Reproducible brand icon derivatives from the approved No. 02 "Loop b" mark.
Creates multi-size ICO sets (16,20,24,32,40,48,64,128,256) and tray state icons
(active mic, muted mic, waiting for phone) with distinct silhouettes/overlays,
not color alone. Source: assets/brand/briskmic-512.png (derived from docs/logos/02-loop.png).
"""
from pathlib import Path
from PIL import Image, ImageDraw

ROOT = Path(__file__).resolve().parents[2]
SRC = ROOT / "assets" / "brand" / "briskmic-512.png"
OUT = ROOT / "assets" / "brand" / "ico"
STATE_OUT = ROOT / "assets" / "brand" / "state"
SIZES = [16, 20, 24, 32, 40, 48, 64, 128, 256]


def base(size: int) -> Image.Image:
    return Image.open(SRC).convert("RGBA").resize((size, size), Image.LANCZOS)


def badge_canvas(size: int) -> Image.Image:
    """Draw on 4x supersampled canvas then downsample for crisp small icons."""
    scale = 4
    n = size * scale
    img = base(n)
    d = ImageDraw.Draw(img)
    # Badge area bottom-right, dark rounded square for contrast on light/dark panels.
    b = int(n * 0.44)
    x0 = n - b - int(n * 0.02)
    y0 = n - b - int(n * 0.02)
    d.rounded_rectangle([x0, y0, x0 + b, y0 + b], radius=int(b * 0.24), fill=(2, 5, 38, 255), outline=(255, 255, 255, 235), width=max(2, scale))
    cx = x0 + b / 2
    return img, d, cx, y0, b, scale


def mic_glyph(d: ImageDraw.ImageDraw, cx: float, cy: float, r: float, color, scale: int):
    # Capsule + cradle/stand silhouette.
    d.rounded_rectangle([cx - r * 0.34, cy - r * 0.95, cx + r * 0.34, cy + r * 0.15], radius=r * 0.34, fill=color)
    d.arc([cx - r * 0.72, cy - r * 0.45, cx + r * 0.72, cy + r * 0.62], 0, 180, fill=color, width=max(2, int(r * 0.2)))
    w = max(2, int(r * 0.2))
    d.line([cx, cy + r * 0.6, cx, cy + r * 1.0], fill=color, width=w)
    d.line([cx - r * 0.5, cy + r * 1.0, cx + r * 0.5, cy + r * 1.0], fill=color, width=w)


def make_state(kind: str, size: int) -> Image.Image:
    img, d, cx, y0, b, scale = badge_canvas(size)
    cy = y0 + b / 2
    r = b * 0.34
    white = (242, 245, 247, 255)
    if kind == "mic-active":
        mic_glyph(d, cx, cy - r * 0.05, r, (116, 230, 193, 255), scale)
    elif kind == "mic-muted":
        d.ellipse([cx - r, cy - r, cx + r, cy + r], outline=white, width=max(2, scale))
        mic_glyph(d, cx, cy - r * 0.05, r * 0.78, white, scale)
        d.line([cx - r * 1.05, cy - r * 1.05, cx + r * 1.05, cy + r * 1.05], fill=(255, 255, 255, 255), width=max(3, int(scale * 1.8)))
        d.line([cx - r * 1.05, cy - r * 1.05, cx + r * 1.05, cy + r * 1.05], fill=(255, 134, 141, 255), width=max(1, scale))
    elif kind == "mic-waiting":
        # Clock/hourglass outline: distinct waiting silhouette.
        d.ellipse([cx - r, cy - r, cx + r, cy + r], outline=(255, 184, 118, 255), width=max(2, scale))
        d.line([cx, cy, cx, cy - r * 0.62], fill=white, width=max(2, scale))
        d.line([cx, cy, cx + r * 0.52, cy + r * 0.22], fill=white, width=max(2, scale))
    else:
        mic_glyph(d, cx, cy, r, white, scale)
    return img.resize((size, size), Image.LANCZOS)


def save_ico(images: list[Image.Image], path: Path):
    """Write a multi-size ICO containing PNG-encoded frames (valid since Vista).
    Each frame keeps the exact pixels produced by the reproducible pipeline."""
    import io, struct
    frames = []
    for im in images:
        buf = io.BytesIO()
        im.save(buf, format="PNG")
        frames.append((im.width, im.height, buf.getvalue()))
    header = struct.pack("<HHH", 0, 1, len(frames))
    offset = 6 + 16 * len(frames)
    directory = b""
    payload = b""
    for w, h, data in frames:
        directory += struct.pack(
            "<BBBBHHII",
            0 if w >= 256 else w,
            0 if h >= 256 else h,
            0,
            0,
            1,
            32,
            len(data),
            offset,
        )
        offset += len(data)
        payload += data
    path.write_bytes(header + directory + payload)


def main():
    OUT.mkdir(parents=True, exist_ok=True)
    STATE_OUT.mkdir(parents=True, exist_ok=True)
    base_imgs = [base(s) for s in SIZES]
    save_ico(base_imgs, OUT / "briskmic.ico")
    # Also a standalone 256 PNG for installer/manifest previews.
    base_imgs[-1].save(OUT / "briskmic-256.png")
    for kind in ["mic-active", "mic-muted", "mic-waiting"]:
        imgs = [make_state(kind, s) for s in SIZES]
        save_ico(imgs, OUT / f"{kind}.ico")
        for s in [16, 24, 32, 48, 64]:
            make_state(kind, s).save(STATE_OUT / f"{kind}-{s}.png")
    for s in SIZES:
        base(s).save(STATE_OUT / f"briskmic-{s}.png")
    print("icons written:", OUT, STATE_OUT)


if __name__ == "__main__":
    main()
