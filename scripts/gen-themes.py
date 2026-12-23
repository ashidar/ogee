#!/usr/bin/env python3
"""Generate src/ui/theme/themes.rs from opencode's built-in theme table.

opencode keeps its themes as one JSON document whose tokens reference each
other (`$hue.neutral.100`, `$text.base`) and whose hue scales live per mode.
This script merges each theme's `base` under its `dark` mode, resolves the
references, maps the tokens onto the slots ogee needs and writes a Rust table.

Usage:
    curl -fsSL -o /tmp/themes.json \
        https://raw.githubusercontent.com/anomalyco/opencode/dev/\
packages/cli-rs/crates/ui/src/theme/generated/themes.json
    scripts/gen-themes.py /tmp/themes.json
"""

import json
import sys
from pathlib import Path

LABELS = {
    "aura": "Aura",
    "ayu": "Ayu",
    "carbonfox": "Carbonfox",
    "catppuccin": "Catppuccin",
    "catppuccin-frappe": "Catppuccin Frappe",
    "catppuccin-macchiato": "Catppuccin Macchiato",
    "cobalt2": "Cobalt2",
    "cursor": "Cursor",
    "dracula": "Dracula",
    "everforest": "Everforest",
    "flexoki": "Flexoki",
    "github": "GitHub",
    "gruvbox": "Gruvbox",
    "kanagawa": "Kanagawa",
    "lucent-orng": "Lucent Orng",
    "material": "Material",
    "matrix": "Matrix",
    "mercury": "Mercury",
    "monokai": "Monokai",
    "nightowl": "Night Owl",
    "nord": "Nord",
    "one-dark": "One Dark",
    "opencode": "OpenCode",
    "opencode-classic": "OpenCode Classic",
    "orng": "Orng",
    "osaka-jade": "Osaka Jade",
    "palenight": "Palenight",
    "rosepine": "Rose Pine",
    "solarized": "Solarized",
    "synthwave84": "Synthwave '84",
    "tokyonight": "Tokyo Night",
    "vercel": "Vercel",
    "vesper": "Vesper",
    "zenburn": "Zenburn",
}

STEPS = ["100", "200", "300", "400", "500", "600", "700", "800", "900"]


# --- document handling ------------------------------------------------------


def merge(base, mode):
    """opencode's mergeTheme: a mode value wins, objects merge deeply."""
    if not isinstance(base, dict) or not isinstance(mode, dict):
        return mode if mode is not None else base
    out = dict(base)
    for key, value in mode.items():
        out[key] = merge(base.get(key), value) if isinstance(value, dict) else value
    return out


def lookup(doc, path):
    value = doc
    for part in path.split("."):
        if not isinstance(value, dict) or part not in value:
            return None
        value = value[part]
    return value


def hue_scales(doc):
    source = doc.get("hue") or {}
    scales = {}

    def scale(name, stack=()):
        if name in scales:
            return scales[name]
        value = source.get(name)
        if isinstance(value, str) and value.startswith("$hue."):
            target = value[len("$hue.") :]
            if target in stack:
                raise SystemExit(f"circular hue alias: {stack} -> {target}")
            scales[name] = scale(target, stack + (name,))
        elif isinstance(value, dict):
            steps = [value.get(step) for step in STEPS]
            if not all(isinstance(step, str) and step.startswith("#") for step in steps):
                raise SystemExit(f"hue {name} is incomplete")
            scales[name] = [hex_rgb(step) for step in steps]
        else:
            scales[name] = None
        return scales[name]

    for name in source:
        scale(name)
    return scales


def hex_rgb(text):
    text = text.lstrip("#")
    if len(text) in (3, 4):
        text = "".join(c * 2 for c in text[:3])
    return tuple(int(text[i : i + 2], 16) for i in (0, 2, 4))


def resolve(value, doc, hues, seen=()):
    """A token to an RGB tuple, or None for `transparent` and missing refs."""
    if isinstance(value, str):
        if value == "transparent":
            return None
        if value.startswith("$hue."):
            _, _, rest = value.partition("$hue.")
            name, _, step = rest.rpartition(".")
            scale = hues.get(name)
            if not scale or step not in STEPS:
                return None
            return scale[STEPS.index(step)]
        if value.startswith("$"):
            path = value[1:]
            if path in seen:
                return None
            target = lookup(doc, path)
            if target is None:
                return None
            return resolve(target, doc, hues, seen + (path,))
        if value.startswith("#"):
            return hex_rgb(value)
    return None


def pick(doc, hues, *paths, fallback=None):
    for path in paths:
        # Hue paths live under aliases (`interactive` is `$hue.blue`), so they
        # have to go through reference resolution rather than plain lookup.
        if path.startswith("hue."):
            color = resolve("$" + path, doc, hues)
        else:
            raw = lookup(doc, path)
            color = resolve(raw, doc, hues) if raw is not None else None
        if color:
            return color
    return fallback


# --- mapping ----------------------------------------------------------------


def palette(theme):
    document = theme["document"]
    mode = "dark" if "dark" in document else next(k for k in ("light",) if k in document)
    doc = merge(document.get("base", {}), document.get(mode))
    hues = hue_scales(doc)
    accent = pick(doc, hues, "hue.interactive.400", "hue.accent.400", fallback=(80, 160, 220))

    return {
        "name": theme["name"],
        "label": LABELS.get(theme["name"], theme["name"].title()),
        "background": pick(doc, hues, "background.base", fallback=(30, 30, 30)),
        "surface": pick(doc, hues, "background.raised.base", "background.base"),
        "raised": pick(doc, hues, "background.raised.high", "background.raised.base"),
        "raised_high": pick(doc, hues, "background.raised.max", "background.raised.high"),
        "border": pick(doc, hues, "border.base", "scrollbar.base"),
        "text": pick(doc, hues, "text.base", fallback=(204, 204, 204)),
        "muted": pick(doc, hues, "text.muted", "text.faint", "text.base"),
        "accent": accent,
        "selection": pick(
            doc,
            hues,
            "background.action.primary.$focused",
            "background.action.primary.$hovered",
            fallback=accent,
        ),
        "selection_text": pick(doc, hues, "text.action.primary.$focused", "text.base"),
        "added_bg": pick(doc, hues, "diff.background.added", fallback=(36, 55, 34)),
        "added_fg": pick(doc, hues, "diff.text.added", "text.feedback.success.base"),
        "removed_bg": pick(doc, hues, "diff.background.removed", fallback=(58, 36, 36)),
        "removed_fg": pick(doc, hues, "diff.text.removed", "text.feedback.error.base"),
        "hunk_bg": pick(doc, hues, "diff.background.context", "background.raised.base"),
        "hunk_fg": pick(doc, hues, "diff.text.hunkHeader", "text.muted"),
        "warning": pick(doc, hues, "text.feedback.warning.base", "hue.orange.400", fallback=accent),
        "error": pick(doc, hues, "text.feedback.error.base", "hue.red.400", fallback=(228, 103, 107)),
        "info": pick(doc, hues, "text.feedback.info.base", "hue.blue.400", fallback=accent),
        "syntax_keyword": pick(doc, hues, "syntax.keyword", "text.base"),
        "syntax_type": pick(doc, hues, "syntax.type", "syntax.keyword"),
        "syntax_function": pick(doc, hues, "syntax.function", "syntax.keyword"),
        "syntax_string": pick(doc, hues, "syntax.string", "text.base"),
        "syntax_number": pick(doc, hues, "syntax.number", "syntax.string"),
        "syntax_comment": pick(doc, hues, "syntax.comment", "text.muted"),
        "syntax_heading": pick(doc, hues, "markdown.heading", "syntax.keyword"),
        "syntax_link": pick(doc, hues, "markdown.link", "hue.interactive.400", fallback=accent),
        "syntax_code": pick(doc, hues, "markdown.code", "syntax.string"),
        "match_bg": pick(
            doc,
            hues,
            "background.action.primary.$focused",
            "background.action.primary.$hovered",
            "hue.accent.400",
            fallback=accent,
        ),
    }


# --- emit -------------------------------------------------------------------

FIELDS = [
    "background",
    "surface",
    "raised",
    "raised_high",
    "border",
    "text",
    "muted",
    "accent",
    "selection",
    "selection_text",
    "added_bg",
    "added_fg",
    "removed_bg",
    "removed_fg",
    "hunk_bg",
    "hunk_fg",
    "warning",
    "error",
    "info",
    "syntax_keyword",
    "syntax_type",
    "syntax_function",
    "syntax_string",
    "syntax_number",
    "syntax_comment",
    "syntax_heading",
    "syntax_link",
    "syntax_code",
    "match_bg",
]


def emit(palettes, source):
    out = [
        "//! Colour palettes ported from opencode's built-in themes.",
        "//!",
        "//! Generated by `scripts/gen-themes.py` from",
        f"//! {source}",
        "//! Do not edit by hand.",
        "",
        "use ratatui::style::Color;",
        "",
        "use super::Palette;",
        "",
        "pub(crate) const PALETTES: &[Palette] = &[",
    ]
    for entry in palettes:
        out.append("    Palette {")
        out.append(f'        name: "{entry["name"]}",')
        out.append(f'        label: "{entry["label"]}",')
        for field in FIELDS:
            r, g, b = entry[field]
            out.append(f"        {field}: Color::Rgb({r}, {g}, {b}),")
        out.append("    },")
    out.append("];")
    out.append("")
    return "\n".join(out)


def main():
    if len(sys.argv) != 2:
        raise SystemExit(__doc__)
    path = Path(sys.argv[1])
    data = json.loads(path.read_text())
    themes = data["themes"] if isinstance(data, dict) else data
    palettes = sorted((palette(theme) for theme in themes), key=lambda item: item["label"].lower())
    source = (
        "https://github.com/anomalyco/opencode/blob/dev/"
        "packages/cli-rs/crates/ui/src/theme/generated/themes.json"
    )
    target = Path(__file__).resolve().parent.parent / "src/ui/theme/themes.rs"
    target.write_text(emit(palettes, source))
    print(f"wrote {target} with {len(palettes)} themes")


if __name__ == "__main__":
    main()
