#!/usr/bin/env python3
# === START: [2026-12-08] Генератор иконки Remote Shell (терминал >_ + индикатор удалённой связи) в .icns и Android PNG ===
import math
import os
import struct
import subprocess
import zlib


def clamp(v, lo=0.0, hi=1.0):
    return lo if v < lo else hi if v > hi else v


def smoothstep(edge0, edge1, x):
    t = clamp((x - edge0) / (edge1 - edge0))
    return t * t * (3.0 - 2.0 * t)


def sdf_rounded_box(px, py, cx, cy, hw, hh, r):
    dx = abs(px - cx) - hw + r
    dy = abs(py - cy) - hh + r
    return math.hypot(max(dx, 0.0), max(dy, 0.0)) + min(max(dx, dy), 0.0) - r


def sdf_segment(px, py, ax, ay, bx, by):
    pax, pay = px - ax, py - ay
    bax, bay = bx - ax, by - ay
    denom = bax * bax + bay * bay
    h = clamp((pax * bax + pay * bay) / denom) if denom > 1e-9 else 0.0
    return math.hypot(pax - bax * h, pay - bay * h)


def sdf_u_letter(px, py):
    # Centered around x=0.53, y in [0.40, 0.75]
    # Left vertical + right vertical + bottom arc
    cx, top_y, arc_cy, radius = 0.53, 0.42, 0.62, 0.125
    thickness = 0.042
    d_left = sdf_segment(px, py, cx - radius, top_y, cx - radius, arc_cy) - thickness
    d_right = sdf_segment(px, py, cx + radius, top_y, cx + radius, arc_cy) - thickness
    if py >= arc_cy:
        d_arc = abs(math.hypot(px - cx, py - arc_cy) - radius) - thickness
    else:
        d_arc = 1.0
    return min(d_left, d_right, d_arc)


def sample_pixel(u, v):
    # Outer macOS-style squircle
    d_outer = sdf_rounded_box(u, v, 0.5, 0.5, 0.44, 0.44, 0.19)
    if d_outer > 0.02:
        return (0.0, 0.0, 0.0, 0.0)

    alpha = 1.0 - smoothstep(-0.008, 0.008, d_outer)

    # Deep indigo-graphite gradient (#090F1C -> #16243E)
    r = 9.0 + (1.0 - v) * 13.0
    g = 15.0 + (1.0 - v) * 21.0
    b = 28.0 + (1.0 - v) * 34.0

    # Top terminal titlebar strip inside squircle
    if v < 0.27:
        t_bar = 1.0 - smoothstep(0.255, 0.27, v)
        r = r * (1.0 - t_bar) + 24.0 * t_bar
        g = g * (1.0 - t_bar) + 34.0 * t_bar
        b = b * (1.0 - t_bar) + 52.0 * t_bar

    # 1px divider below titlebar
    d_div = abs(v - 0.27)
    if d_div < 0.008:
        t_div = 1.0 - smoothstep(0.0, 0.008, d_div)
        r = r * (1.0 - t_div * 0.45) + 56.0 * t_div * 0.45
        g = g * (1.0 - t_div * 0.45) + 189.0 * t_div * 0.45
        b = b * (1.0 - t_div * 0.45) + 248.0 * t_div * 0.45

    # 3 traffic light dots in terminal header
    dots = [
        (0.22, 0.175, (239.0, 68.0, 68.0)),
        (0.295, 0.175, (245.0, 158.0, 11.0)),
        (0.37, 0.175, (34.0, 197.0, 94.0)),
    ]
    for dx, dy, (dr, dg, db) in dots:
        dd = math.hypot(u - dx, v - dy) - 0.023
        if dd < 0.008:
            t_dot = 1.0 - smoothstep(-0.006, 0.006, dd)
            r = r * (1.0 - t_dot) + dr * t_dot
            g = g * (1.0 - t_dot) + dg * t_dot
            b = b * (1.0 - t_dot) + db * t_dot

    # Subtle neon-cyan border rim (#38BDF8)
    if d_outer > -0.026:
        t_rim = smoothstep(-0.026, -0.012, d_outer)
        r = r * (1.0 - t_rim * 0.65) + 56.0 * t_rim * 0.65
        g = g * (1.0 - t_rim * 0.65) + 189.0 * t_rim * 0.65
        b = b * (1.0 - t_rim * 0.65) + 248.0 * t_rim * 0.65

    # Large crisp prompt chevron ">" (#38BDF8)
    d_chev = min(
        sdf_segment(u, v, 0.22, 0.46, 0.39, 0.59),
        sdf_segment(u, v, 0.39, 0.59, 0.22, 0.72),
    ) - 0.036
    if d_chev < 0.01:
        t_c = 1.0 - smoothstep(-0.006, 0.006, d_chev)
        r = r * (1.0 - t_c) + 56.0 * t_c
        g = g * (1.0 - t_c) + 189.0 * t_c
        b = b * (1.0 - t_c) + 248.0 * t_c

    # Glowing emerald terminal cursor "_" (#4ADE80)
    d_cur = sdf_rounded_box(u, v, 0.55, 0.72, 0.095, 0.034, 0.012)
    if d_cur < 0.045:
        glow = math.exp(-max(d_cur, 0.0) * 42.0) * 0.35
        r = min(255.0, r + 74.0 * glow)
        g = min(255.0, g + 222.0 * glow)
        b = min(255.0, b + 128.0 * glow)
    if d_cur < 0.01:
        t_cur = 1.0 - smoothstep(-0.006, 0.006, d_cur)
        r = r * (1.0 - t_cur) + 74.0 * t_cur
        g = g * (1.0 - t_cur) + 222.0 * t_cur
        b = b * (1.0 - t_cur) + 128.0 * t_cur

    # Remote connection indicator in top-right: glowing node + two concentric signal arcs
    nx, ny = 0.76, 0.44
    dist_node = math.hypot(u - nx, v - ny)
    d_node = dist_node - 0.040
    if d_node < 0.05:
        glow_n = math.exp(-max(d_node, 0.0) * 40.0) * 0.40
        r = min(255.0, r + 74.0 * glow_n)
        g = min(255.0, g + 222.0 * glow_n)
        b = min(255.0, b + 128.0 * glow_n)
    if d_node < 0.01:
        t_n = 1.0 - smoothstep(-0.006, 0.006, d_node)
        r = r * (1.0 - t_n) + 74.0 * t_n
        g = g * (1.0 - t_n) + 222.0 * t_n
        b = b * (1.0 - t_n) + 128.0 * t_n

    # Two concentric arcs radiating toward bottom-left / top-right (visible in upper-right quadrant)
    if u >= nx - 0.04 and v <= ny + 0.04:
        for rad, col in ((0.105, (34.0, 211.0, 238.0)), (0.175, (56.0, 189.0, 248.0))):
            d_arc = abs(dist_node - rad) - 0.016
            if d_arc < 0.01:
                t_a = 1.0 - smoothstep(-0.006, 0.006, d_arc)
                r = r * (1.0 - t_a) + col[0] * t_a
                g = g * (1.0 - t_a) + col[1] * t_a
                b = b * (1.0 - t_a) + col[2] * t_a

    return (r, g, b, alpha)


def render_png(size, path):
    rows = bytearray()
    ss = 2 if size >= 128 else 4
    inv_ss2 = 1.0 / (ss * ss)
    for y in range(size):
        rows.append(0)  # PNG filter type 0
        for x in range(size):
            sr = sg = sb = sa = 0.0
            for sy in range(ss):
                for sx in range(ss):
                    u = (x + (sx + 0.5) / ss) / size
                    v = (y + (sy + 0.5) / ss) / size
                    r, g, b, a = sample_pixel(u, v)
                    sr += r * a
                    sg += g * a
                    sb += b * a
                    sa += a
            sa *= inv_ss2
            if sa > 1e-4:
                rr = int(clamp((sr * inv_ss2) / sa, 0.0, 255.0))
                gg = int(clamp((sg * inv_ss2) / sa, 0.0, 255.0))
                bb = int(clamp((sb * inv_ss2) / sa, 0.0, 255.0))
            else:
                rr = gg = bb = 0
            aa = int(clamp(sa * 255.0, 0.0, 255.0))
            rows.extend((rr, gg, bb, aa))

    def chunk(tag, data):
        return struct.pack(">I", len(data)) + tag + data + struct.pack(">I", zlib.crc32(tag + data) & 0xFFFFFFFF)

    ihdr = struct.pack(">IIBBBBB", size, size, 8, 6, 0, 0, 0)
    idat = zlib.compress(bytes(rows), 9)
    png = b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", ihdr) + chunk(b"IDAT", idat) + chunk(b"IEND", b"")
    with open(path, "wb") as f:
        f.write(png)


def main():
    root = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
    assets_dir = os.path.join(root, "assets")
    iconset_dir = os.path.join(assets_dir, "AppIcon.iconset")
    os.makedirs(iconset_dir, exist_ok=True)

    specs = [
        ("icon_16x16.png", 16),
        ("icon_16x16@2x.png", 32),
        ("icon_32x32.png", 32),
        ("icon_32x32@2x.png", 64),
        ("icon_128x128.png", 128),
        ("icon_128x128@2x.png", 256),
        ("icon_256x256.png", 256),
        ("icon_256x256@2x.png", 512),
        ("icon_512x512.png", 512),
        ("icon_512x512@2x.png", 1024),
    ]
    for name, sz in specs:
        render_png(sz, os.path.join(iconset_dir, name))

    icns_path = os.path.join(assets_dir, "AppIcon.icns")
    subprocess.run(["iconutil", "-c", "icns", iconset_dir, "-o", icns_path], check=True)
    print(f"Generated {icns_path}")

    android_icon_dir = os.path.join(root, "android", "res", "mipmap-xxxhdpi")
    os.makedirs(android_icon_dir, exist_ok=True)
    android_icon_path = os.path.join(android_icon_dir, "ic_launcher.png")
    render_png(256, android_icon_path)
    print(f"Generated {android_icon_path}")

    # === START: [2026-12-09] Иконки для Linux (icon_256.png) и Windows (AppIcon.ico) ===
    linux_icon_path = os.path.join(assets_dir, "icon_256.png")
    render_png(256, linux_icon_path)
    print(f"Generated {linux_icon_path}")

    ico_path = os.path.join(assets_dir, "AppIcon.ico")
    ico_sizes = [16, 32, 48, 256]
    ico_images = []
    for sz in ico_sizes:
        tmp_png = os.path.join(iconset_dir, f"_tmp_{sz}.png")
        render_png(sz, tmp_png)
        with open(tmp_png, "rb") as f:
            ico_images.append((sz, f.read()))
        os.remove(tmp_png)

    header = struct.pack("<HHH", 0, 1, len(ico_images))
    offset = 6 + 16 * len(ico_images)
    entries = []
    for sz, data in ico_images:
        w = 0 if sz >= 256 else sz
        h = 0 if sz >= 256 else sz
        entries.append(struct.pack("<BBBBHHII", w, h, 0, 0, 1, 32, len(data), offset))
        offset += len(data)
    with open(ico_path, "wb") as f:
        f.write(header)
        for entry in entries:
            f.write(entry)
        for _, data in ico_images:
            f.write(data)
    print(f"Generated {ico_path}")
    # === END: [2026-12-09] Иконки для Linux (icon_256.png) и Windows (AppIcon.ico) ===


if __name__ == "__main__":
    main()
# === END: [2026-12-08] Генератор иконки Remote Shell (терминал >_ + индикатор удалённой связи) в .icns и Android PNG ===
