#!/usr/bin/env python3
"""Write bench-sheet.pdf: which ordered part goes at which label on the board,
in soldering order, with a labelled map of the board (`make bench-sheet`).

Labels and quantities come from bom.csv and digikey-cart.csv. The Newark order
is not in a CSV; it is the NEWARK table here (see README.md, Ordering). The
"which way round" notes are written by hand from the board file's pads; review
them if the board changes. The script stops if a part in either file is missing
from the sheet or if the quantities disagree.
Usage: gen_bench_sheet.py MAP.svg OUT.html OUT.pdf CHROME (plain Python 3)."""
import csv
import html
import pathlib
import subprocess
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent

# mpn: (Newark number, ordered, needed, labels if not a board part)
NEWARK = {"34.51.7.005.5010": ("26M7138", 8, 7, None),
          "1757019": ("71C4152", 7, 7, "plugs into J11-J17")}

# (step title, [(mpn, what it looks like, which way round, label override)])
STEPS = [
    ("1. USB socket (surface mount, do it first)", [
        ("USB4125-GF-A", "USB-C socket", "Opening faces the left board edge.", None)]),
    ("2. Diodes and resistors (lie flat)", [
        ("1N4148", "Small glass diode, one band", "<b>Band to the left</b>, at the square pad marked K.", None),
        ("CFR-25JB-52-330R", "330 &Omega;: orange orange brown gold", "Either way.", None),
        ("CFR-25JB-52-1K", "1 k: brown black <b>red</b> gold", "Either way. Easy to confuse with 10&nbsp;k.", None),
        ("CFR-25JB-52-10K", "10 k: brown black <b>orange</b> gold", "Either way. Easy to confuse with 1&nbsp;k.", None),
        ("CFR-25JB-52-5K1", "5.1 k: green brown red gold", "Either way.", None),
        ("CFR-25JB-52-4K7", "4.7 k: yellow violet red gold", "Either way.", None)]),
    ("3. Small upright parts", [
        ("LTV-817", "Black 4-leg chip", "<b>Pin 1 (dot) at the square pad, top right.</b> The U label is below the chip.", None),
        ("2N3904TF", "Black 3-leg transistor, one flat face", "<b>Flat face down</b>, towards the dev boards. Match the outline.", None),
        ("WP710A10ID", "3 mm <b>red</b> LED", "<b>Short leg down</b>, in the square pad.", None),
        ("WP710A10GD", "3 mm <b>green</b> LED", "<b>Short leg left</b>, in the square pad.", None),
        ("C317C104K5R5TA", "Small ceramic capacitor, 100 nF", "Either way.", None),
        ("V56ZA2P", "Coated disc, two legs", "Either way.", None),
        ("MF-RHT200-0", "Resettable fuse, two legs", "Either way.", None),
        ("TSW-102-07-T-S", "2-pin header", "Short pins into the board.", None),
        ("TSW-103-07-T-S", "3-pin header", "Short pins into the board.", None)]),
    ("4. Tall parts and terminals", [
        ("EEU-FR1A471", "Round can, 470 &micro;F 10 V", "<b>Long leg (+) left</b>, at the + mark. Stripe on the can is minus.", None),
        ("1729128", "Green screw terminal", "Wire openings face the left board edge.", None),
        ("1757242", "Green 2-way header, open front", "Opening faces the top board edge.", None)]),
    ("5. Relays", [
        ("34.51.7.005.5010", "Slim relay", "Fits one way: the three contact pins at the top, the two close-together coil pins at the bottom. <b>Do not wash the board.</b>", None)]),
    ("6. Dev board sockets", [
        ("SSW-116-01-T-S", "16-way socket strip", "C6 board, <b>left</b> outline: rows J1 and J3. Use the dev board as a jig.", "not printed (A1)"),
        ("SSW-115-01-T-S", "15-way socket strip", "H2 board, <b>right</b> outline: rows J1 and J3. Use the dev board as a jig.", "not printed (A2)")]),
    ("7. No soldering", [
        ("SNT-100-BK-T", "Black jumper shunt", "Push onto JP1. Take it off before using the H2 board's USB port.", "on JP1"),
        ("1757019", "Green 2-way screw plug", "One per zone. Takes the zone wires.", None),
        ("1427DINCLIP", "DIN clips, 1 pack (2 clips, 4 screws)", "<b>Hook end up.</b> With the printed box, they go on the box, not the board.", "not printed (H5 H6)")]),
]


def load():
    """mpn -> dict(shop, code, ordered, needed, labels), from the order and the BOM."""
    with open(ROOT / "bom.csv", newline="") as f:
        bom = {r["mpn"]: r for r in csv.DictReader(f) if r["mpn"]}
    with open(ROOT / "digikey-cart.csv", newline="") as f:
        cart = {r["Manufacturer Part Number"]: r for r in csv.DictReader(f)}
    parts = {}
    for mpn, r in cart.items():
        parts[mpn] = dict(shop="Digi-Key", code=r["Digi-Key Part Number"], ordered=int(r["Quantity"]), needed=int(r["Needed"]))
    for mpn, (code, ordered, needed, _) in NEWARK.items():
        assert mpn not in parts, mpn
        parts[mpn] = dict(shop="Newark", code=code, ordered=ordered, needed=needed)
    for mpn, p in parts.items():
        p["labels"] = bom[mpn]["refs"] if mpn in bom else (NEWARK[mpn][3] if mpn in NEWARK else None)
        assert p["ordered"] >= p["needed"], mpn
        # Sockets come two to a dev board; one clip pack covers two labels.
        if mpn in bom and not mpn.startswith("SSW-") and mpn != "1427DINCLIP":
            assert p["needed"] == int(bom[mpn]["qty"]) == len(p["labels"].split()), mpn
    assert not set(bom) - set(parts), "in bom.csv, never ordered: %s" % (set(bom) - set(parts))
    listed = [row[0] for _, rows in STEPS for row in rows]
    assert sorted(listed) == sorted(parts), "sheet and orders differ: %s" % (set(listed) ^ set(parts))
    return parts


CSS = """
@page { size: letter portrait; margin: 11mm 11mm 10mm }
* { box-sizing: border-box }
body { font: 8.4pt/1.2 Helvetica, Arial, sans-serif; margin: 0; color: #000 }
h1 { font-size: 15pt; margin: 0 0 1mm } h2 { font-size: 12pt; margin: 0 0 2mm }
p { margin: 0 0 2mm }
table { border-collapse: collapse; width: 100%; table-layout: fixed }
th { text-align: left; font-size: 7.5pt; border-bottom: 1pt solid #000; padding: 1mm }
td { border-bottom: .4pt solid #999; padding: .85mm 1mm; vertical-align: top }
tr { break-inside: avoid } tbody { break-inside: avoid }
.step td { font-weight: bold; background: #e6e6e6; border-bottom: .6pt solid #000 }
.box { display: inline-block; width: 3.2mm; height: 3.2mm; border: .8pt solid #000 }
.lab { font-weight: bold } .code { font-size: 7.2pt; color: #333 }
.map { break-inside: avoid; margin-top: 4mm } .map img { display: block; width: 94%; margin: 1mm auto 2mm }
li { margin-bottom: 1mm } ul { margin: 0; padding-left: 5mm }
"""


def main(svg, out_html, out_pdf, chrome):
    parts = load()
    body = []
    for title, rows in STEPS:
        body.append('<tbody><tr class="step"><td colspan="6">%s</td></tr>' % html.escape(title))
        for mpn, look, way, label in rows:
            p = parts[mpn]
            body.append('<tr><td><span class="box"></span></td><td class="lab">%s</td><td>%s</td>'
                        '<td>%s<br><span class="code">%s %s</span></td><td><b>%d</b> of %d</td><td>%s</td></tr>'
                        % (html.escape(label or p["labels"]), look, html.escape(mpn), p["shop"],
                           html.escape(p["code"]), p["needed"], p["ordered"], way))
        body.append("</tbody>")
    page = """<!DOCTYPE html><html lang="en"><head><meta charset="utf-8"><title>EmberHeat carrier board bench sheet</title><style>%s</style></head><body>
<h1>EmberHeat carrier board: bench sheet</h1>
<p>For the board marked <b>rev 1, 2026-11-15</b>. Hold it with the zone terminals (Z1-Z7) at the top; left, right, up and down below mean that view. Shortest parts first.</p>
<table><colgroup><col style="width:4%%"><col style="width:19%%"><col style="width:20%%"><col style="width:22%%"><col style="width:8%%"><col style="width:27%%"></colgroup>
<thead><tr><th></th><th>Label on board</th><th>Looks like</th><th>Part number on bag</th><th>Fit / bought</th><th>Which way round</th></tr></thead>%s</table>
<section class="map"><h2>Where the labels are</h2><img src="%s" alt="Board map">
<ul><li><b>Zone number:</b> K, U, Q, D and RV labels end in the zone number (K3 is zone 3). Zone lights are D11-D17 and terminals J11-J17.</li>
<li><b>Resistors in each zone column</b> (n is the zone), top to bottom: Rn1 330 &Omega;, Rn2 1 k, Rn3 10 k, Rn4 1 k.</li>
<li><b>Leave J4 empty.</b> Nothing was bought for it.</li>
<li><b>J1 and J3 appear more than once.</b> Inside the two dev board outlines they name the dev boards' own pin rows. The USB socket J1 is at the left edge and the sensor header J3 is under "1-WIRE".</li>
<li><b>Before power:</b> check every diode, LED, chip, transistor and C1 again, and check +5V / GND on J2. J2 has no reverse protection.</li>
<li><b>Dev boards stay out</b> until the first test in README.md is done.</li></ul></section></body></html>""" % (
        CSS, "".join(body), pathlib.Path(svg).resolve().as_uri())
    pathlib.Path(out_html).write_text(page)
    subprocess.run([chrome, "--headless", "--disable-gpu", "--no-pdf-header-footer",
                    "--print-to-pdf=" + str(pathlib.Path(out_pdf).resolve()),
                    pathlib.Path(out_html).resolve().as_uri()], check=True, stderr=subprocess.DEVNULL)
    print("%d parts, %d pieces to fit" % (len(parts), sum(p["needed"] for p in parts.values())))


if __name__ == "__main__":
    main(*sys.argv[1:])
