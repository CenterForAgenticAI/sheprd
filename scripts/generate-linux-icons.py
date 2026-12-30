#!/usr/bin/env python3
"""Derive platform SVGs from Sheprd's canonical paw (standard library only).

Linux uses a circular mask; desktop tiles keep platform-specific margins.
This runs first in `just icons`, before the native raster/package generators.
"""
from copy import deepcopy
from pathlib import Path
import xml.etree.ElementTree as ET

ASSETS = Path(__file__).resolve().parents[1] / "assets/icons"
SVG = "{http://www.w3.org/2000/svg}"
ET.register_namespace("", SVG[1:-1])


def artwork(source, shape="circle", worktree=False, badge=False):
    canonical = ET.fromstring(source)
    defs = deepcopy(canonical.find(f"{SVG}defs"))
    paw = deepcopy(canonical.find(f"{SVG}g"))
    if defs is None or paw is None or len(paw) != 5:
        raise ValueError("Canonical avatar must contain its gradient and five paw shapes")
    if worktree:
        # Recolor only the background: the cream paw stays bright, unlike a
        # luminance remap which turns the foreground into low-contrast red.
        for stop, color in zip(defs.iter(f"{SVG}stop"), ("#df4b62", "#991f43"), strict=True):
            stop.set("stop-color", color)
    icon = ET.Element(f"{SVG}svg", {
        "width": "1024", "height": "1024", "viewBox": "0 0 1024 1024",
        "role": "img", "aria-labelledby": "title desc",
    })
    ET.SubElement(icon, f"{SVG}title", id="title").text = "Sheprd"
    description = (
        "Cream paw on a transparent background for the GitHub App badge."
        if shape == "transparent"
        else "Cream paw on a " + ("berry-red development" if worktree else "warm orange") + " gradient."
    )
    ET.SubElement(icon, f"{SVG}desc", id="desc").text = description
    ET.SubElement(icon, f"{SVG}metadata").text = "Derived from sheprd-avatar.svg; original Sheprd artwork, Apache-2.0."
    if shape != "transparent":
        icon.append(defs)
    if shape == "circle":
        ET.SubElement(icon, f"{SVG}circle", cx="512", cy="512", r="448", fill="url(#background)")
    elif shape == "tile":
        ET.SubElement(icon, f"{SVG}rect", x="64", y="64", width="896", height="896", rx="192", fill="url(#background)")
    elif shape == "square":
        ET.SubElement(icon, f"{SVG}rect", width="1024", height="1024", fill="url(#background)")
    elif shape == "transparent":
        pass
    else:
        raise ValueError(f"Unknown icon shape: {shape}")
    paw.set("transform", {
        "square": "scale(10.24)",
        "transparent": "matrix(13.312 0 0 13.312 -153.6 -153.6)",
    }.get(shape, "translate(64 64) scale(8.96)"))
    icon.append(paw)
    if badge:
        ET.SubElement(icon, f"{SVG}circle", cx="839", cy="185", r="135", fill="#c93647", stroke="#fff8f0", **{"stroke-width": "20"})
        # Outlined numeral, independent of installed fonts.
        ET.SubElement(icon, f"{SVG}path", d="M811 152 L842 130 L842 236 M812 236 H874", fill="none", stroke="#fff8f0", **{"stroke-width": "22", "stroke-linecap": "round", "stroke-linejoin": "round"})
    ET.indent(icon, space="  ")
    return ET.tostring(icon, encoding="unicode") + "\n"


def ember_artwork(source):
    """Full-bleed macOS dark appearance. Icon Composer supplies the tile mask."""
    icon = ET.fromstring(source)
    icon.find(f"{SVG}desc").text = "Orange paw on a charcoal gradient."
    defs = icon.find(f"{SVG}defs")
    background = defs.find(f"{SVG}linearGradient")
    ember = ET.SubElement(defs, f"{SVG}linearGradient", id="ember", gradientUnits="userSpaceOnUse",
                         x1="38", y1="21", x2="58", y2="79")
    for stop in list(background):
        background.remove(stop)
    for offset, charcoal, orange in (
        ("0", "#363534", "#ffb77d"), ("0.5", "#272727", "#f39a5a"), ("1", "#171819", "#e57b40"),
    ):
        ET.SubElement(background, f"{SVG}stop", offset=offset, **{"stop-color": charcoal})
        ET.SubElement(ember, f"{SVG}stop", offset=offset, **{"stop-color": orange})
    icon.find(f"{SVG}g").set("fill", "url(#ember)")
    ET.indent(icon, space="  ")
    return ET.tostring(icon, encoding="unicode") + "\n"


def vm_artwork(source):
    """Sheprd VM's tile: the paw on a display, on slate so it is never taken for Sheprd."""
    icon = ET.fromstring(artwork(source, "tile"))
    icon.find(f"{SVG}title").text = "Sheprd VM"
    icon.find(f"{SVG}desc").text = "Orange paw on a computer display, on a slate blue gradient."
    for stop, color in zip(icon.iter(f"{SVG}stop"), ("#4a6785", "#1f3147"), strict=True):
        stop.set("stop-color", color)
    paw = icon.find(f"{SVG}g")
    icon.remove(paw)
    # The display is drawn on a 100-unit canvas whose tile spans 10 to 90.
    display = ET.SubElement(icon, f"{SVG}g", fill="#fff8f0", transform="translate(-48 -48) scale(11.2)")
    ET.SubElement(display, f"{SVG}path", d="M44 66 H56 L58 75 H42 Z")
    ET.SubElement(display, f"{SVG}rect", x="35", y="73.5", width="30", height="4", rx="2")
    ET.SubElement(display, f"{SVG}rect", x="21", y="23", width="58", height="45", rx="6")
    ET.SubElement(display, f"{SVG}rect", x="25", y="27", width="50", height="37", rx="3", fill="#1b2a3d")
    paw.set("fill", "#f39a5a")
    paw.set("transform", "translate(24 19.24) scale(0.52)")
    display.append(paw)
    ET.indent(icon, space="  ")
    return ET.tostring(icon, encoding="unicode") + "\n"


def main():
    source = (ASSETS / "sheprd-avatar.svg").read_text()
    variants = {
        "sheprd-linux.svg": ("circle", False, False),
        "sheprd-linux-worktree.svg": ("circle", True, False),
        "sheprd-icon.svg": ("tile", False, False),
        "sheprd-icon-square.svg": ("square", False, False),
        "sheprd-icon-badge.svg": ("tile", False, True),
        "sheprd-github-app.svg": ("square", False, False),
        "sheprd-github-app-transparent.svg": ("transparent", False, False),
    }
    for name, options in variants.items():
        (ASSETS / name).write_text(artwork(source, *options))
        print(f"Generated assets/icons/{name}")
    (ASSETS / "sheprd-ember.svg").write_text(ember_artwork(source))
    print("Generated assets/icons/sheprd-ember.svg")
    (ASSETS / "sheprd-vm.svg").write_text(vm_artwork(source))
    print("Generated assets/icons/sheprd-vm.svg")


if __name__ == "__main__":
    main()
