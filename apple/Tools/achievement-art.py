#!/usr/bin/env python3
"""The Game Center pictures of apple/GameCenter: the achievements (1024 x 1024 PNG, shown in a
circle), the leaderboards (1024 x 1024) and the challenge (3840 x 2160). Needs rsvg-convert (`brew install librsvg`):

    python3 apple/Tools/achievement-art.py <folder>
"""
import json
import os
import subprocess
import sys

LISTS = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "GameCenter")

BUS = """<rect x="302" y="292" width="420" height="400" rx="56" fill="{c}"/>
<rect x="346" y="396" width="332" height="150" rx="20" fill="#1c1f26"/>
<rect x="402" y="328" width="220" height="36" rx="12" fill="#1c1f26"/>
<circle cx="376" cy="618" r="28" fill="#1c1f26"/><circle cx="648" cy="618" r="28" fill="#1c1f26"/>
<rect x="346" y="680" width="72" height="70" rx="20" fill="{c}"/><rect x="606" y="680" width="72" height="70" rx="20" fill="{c}"/>"""
SIGN = """<rect x="494" y="250" width="36" height="540" rx="18" fill="{c}"/>
<circle cx="512" cy="350" r="130" fill="{c}"/>
<path d="M462 282v136M562 282v136M462 350h100" stroke="#1c1f26" stroke-width="34" stroke-linecap="round" fill="none"/>"""
ROAD = """<path d="M432 270h160l150 490H282z" fill="{c}"/>
<path d="M512 300v70M512 440v90M512 610v120" stroke="#1c1f26" stroke-width="30" stroke-linecap="round"/>"""
CLOCK = """<circle cx="512" cy="500" r="230" fill="none" stroke="{c}" stroke-width="48"/>
<path d="M512 360v140l96 60" stroke="{c}" stroke-width="48" stroke-linecap="round" stroke-linejoin="round" fill="none"/>"""
WAVE = """<path d="M250 420q87-110 174 0t174 0t174 0M250 560q87-110 174 0t174 0t174 0" stroke="{c}" stroke-width="52" stroke-linecap="round" fill="none"/>"""
TICKET = """<g transform="rotate(-14 512 480)"><path d="M282 340h460v90a50 50 0 0 0 0 100v90H282v-90a50 50 0 0 0 0-100z" fill="{c}" stroke="{c}" stroke-width="24" stroke-linejoin="round"/>
<path d="M610 356v248" stroke="#1c1f26" stroke-width="18" stroke-dasharray="26 24"/>
<path d="M350 440h180M350 520h120" stroke="#1c1f26" stroke-width="30" stroke-linecap="round"/></g>"""
MOON = """<path d="M590 262a250 250 0 1 0 170 370a210 210 0 0 1-170-370z" fill="{c}"/>
<circle cx="700" cy="330" r="20" fill="{c}"/><circle cx="770" cy="450" r="14" fill="{c}"/>"""
STAR = """<path d="M512 250l76 158 174 24-127 121 31 173-154-83-154 83 31-173-127-121 174-24z" fill="{c}" stroke="{c}" stroke-width="24" stroke-linejoin="round"/>"""
CROWN = """<path d="M280 640l-34-280 146 110 120-190 120 190 146-110-34 280z" fill="{c}" stroke="{c}" stroke-width="28" stroke-linejoin="round"/>
<rect x="272" y="680" width="480" height="56" rx="22" fill="{c}"/>"""
PODIUM = """<rect x="422" y="580" width="180" height="200" rx="22" fill="{c}"/>
<rect x="222" y="640" width="180" height="140" rx="22" fill="#c9d0da"/>
<rect x="622" y="680" width="180" height="100" rx="22" fill="#d08a5b"/>"""

BRONZE, SILVER, AMBER = "#d08a5b", "#c9d0da", "#ff8b27"
ART = {
    "first_service": (BUS, AMBER, ""),
    "km_10": (ROAD, BRONZE, "10"),
    "km_100": (ROAD, SILVER, "100"),
    "km_1000": (ROAD, AMBER, "1000"),
    "stops_100": (SIGN, SILVER, "100"),
    "stops_1000": (SIGN, AMBER, "1000"),
    "on_time": (CLOCK, AMBER, ""),
    "smooth_ride": (WAVE, AMBER, ""),
    "tickets_100": (TICKET, AMBER, "100"),
    "hours_10": (MOON, SILVER, "10 h"),
    "level_10": (STAR, SILVER, "10"),
    "level_25": (CROWN, AMBER, "25"),
}
BOARDS = {"on_time": CLOCK, "week_km": ROAD, "xp": STAR}
BACK = """<defs><linearGradient id="b" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#2d3138"/><stop offset="1" stop-color="#14161a"/></linearGradient></defs>
<rect width="100%" height="100%" fill="url(#b)"/>"""


def svg(glyph, colour, number):
    # (lettering stays inside the circle Game Center cuts out)
    lift = "translate(97 40) scale(0.81)" if number else "translate(0 -4)"
    text = f'<text x="512" y="850" font-family="Inter Variable, Inter, Helvetica" font-weight="700" font-size="150" text-anchor="middle" fill="#f4f5f7">{number}</text>' if number else ""
    return f"""<svg xmlns="http://www.w3.org/2000/svg" width="1024" height="1024">
{BACK}
<circle cx="512" cy="512" r="468" fill="none" stroke="{colour}" stroke-width="20" opacity="0.55"/>
<g transform="{lift}">{glyph.format(c=colour)}</g>{text}</svg>"""


def board(glyph):
    podium = PODIUM.format(c=AMBER)
    return f"""<svg xmlns="http://www.w3.org/2000/svg" width="1024" height="1024">{BACK}
{podium}<g transform="translate(205 40) scale(0.6)">{glyph.format(c=AMBER)}</g></svg>"""


def challenge():
    """Two buses racing the clock, on a road that runs across the picture."""
    lane = "".join(f'<rect x="{x}" y="1790" width="220" height="28" rx="14" fill="#f4f5f7" opacity="0.5"/>' for x in range(-60, 3840, 400))
    bus = lambda c, x: f'<g transform="translate({x} 560) scale(1.6)">{BUS.format(c=c)}</g>'
    return f"""<svg xmlns="http://www.w3.org/2000/svg" width="3840" height="2160">{BACK}
<rect y="1660" width="3840" height="290" fill="#0d0f12"/>{lane}
{bus(SILVER, 220)}{bus(AMBER, 1982)}
<g transform="translate(1101 80) scale(1.6)">{CLOCK.format(c="#f4f5f7")}</g></svg>"""


def png(path, picture):
    subprocess.run(["rsvg-convert", "-b", "#14161a", "-o", path], input=picture.encode(), check=True)


def main():
    out = sys.argv[1]
    os.makedirs(out, exist_ok=True)
    for a in json.load(open(os.path.join(LISTS, "achievements.json"), encoding="utf-8")):
        name = a["id"].rsplit(".", 1)[1]
        png(os.path.join(out, f"{name}.png"), svg(*ART[name]))
    for b in json.load(open(os.path.join(LISTS, "leaderboards.json"), encoding="utf-8"))["leaderboards"]:
        name = b["id"].rsplit(".", 1)[1]
        png(os.path.join(out, f"leaderboard_{name}.png"), board(BOARDS[name]))
    png(os.path.join(out, "challenge_on_time.png"), challenge())


main()
