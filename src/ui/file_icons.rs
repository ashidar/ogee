//! File-type icons for the Explorer tree.
//!
//! Nerd Font glyphs come from the Devicons set, with Font Awesome document
//! icons for formats that have no language logo. Terminals using the Unicode
//! icon style get one generic file glyph, because plain Unicode has no
//! meaningful per-language symbols.

use ratatui::style::Color;

use crate::config::IconStyle;

/// Generic Font Awesome file glyph shown when no type is recognised.
const FALLBACK_NERD: &str = "\u{f15b}";
/// Generic document glyph used by the Unicode icon style.
const FALLBACK_UNICODE: &str = "▤";

struct TypeIcon {
    extensions: &'static [&'static str],
    glyph: &'static str,
    color: Color,
}

/// Extension table. Matching is case-insensitive.
const TYPES: &[TypeIcon] = &[
    TypeIcon {
        extensions: &["rs"],
        glyph: "\u{e7a8}",
        color: Color::Rgb(222, 165, 132),
    },
    TypeIcon {
        extensions: &["py", "pyi", "ipynb"],
        glyph: "\u{e73c}",
        color: Color::Rgb(53, 114, 165),
    },
    TypeIcon {
        extensions: &["js", "mjs", "cjs"],
        glyph: "\u{e781}",
        color: Color::Rgb(241, 224, 90),
    },
    TypeIcon {
        extensions: &["ts", "mts", "cts"],
        glyph: "\u{e8ca}",
        color: Color::Rgb(49, 120, 198),
    },
    TypeIcon {
        extensions: &["jsx", "tsx"],
        glyph: "\u{e7ba}",
        color: Color::Rgb(97, 218, 251),
    },
    TypeIcon {
        extensions: &["md", "markdown", "mdx"],
        glyph: "\u{e73e}",
        color: Color::Rgb(81, 154, 186),
    },
    TypeIcon {
        extensions: &["json", "jsonc", "json5"],
        glyph: "\u{e80b}",
        color: Color::Rgb(203, 203, 65),
    },
    TypeIcon {
        extensions: &["yaml", "yml"],
        glyph: "\u{e8eb}",
        color: Color::Rgb(203, 23, 30),
    },
    TypeIcon {
        extensions: &["toml", "ini", "conf", "cfg"],
        glyph: "\u{f013}",
        color: Color::Rgb(156, 66, 33),
    },
    TypeIcon {
        extensions: &["html", "htm"],
        glyph: "\u{e736}",
        color: Color::Rgb(227, 76, 38),
    },
    TypeIcon {
        extensions: &["css", "scss", "sass", "less"],
        glyph: "\u{e749}",
        color: Color::Rgb(86, 61, 124),
    },
    TypeIcon {
        extensions: &["go"],
        glyph: "\u{e724}",
        color: Color::Rgb(0, 173, 216),
    },
    TypeIcon {
        extensions: &["c", "h"],
        glyph: "\u{e771}",
        color: Color::Rgb(168, 185, 204),
    },
    TypeIcon {
        extensions: &["cpp", "cc", "cxx", "hpp", "hh", "hxx"],
        glyph: "\u{e7a3}",
        color: Color::Rgb(243, 75, 125),
    },
    TypeIcon {
        extensions: &["java"],
        glyph: "\u{e738}",
        color: Color::Rgb(176, 114, 25),
    },
    TypeIcon {
        extensions: &["kt", "kts"],
        glyph: "\u{e81b}",
        color: Color::Rgb(169, 123, 255),
    },
    TypeIcon {
        extensions: &["swift"],
        glyph: "\u{e755}",
        color: Color::Rgb(255, 172, 69),
    },
    TypeIcon {
        extensions: &["rb"],
        glyph: "\u{e739}",
        color: Color::Rgb(112, 21, 22),
    },
    TypeIcon {
        extensions: &["php"],
        glyph: "\u{e73d}",
        color: Color::Rgb(79, 93, 149),
    },
    TypeIcon {
        extensions: &["sh", "bash", "zsh", "fish"],
        glyph: "\u{e795}",
        color: Color::Rgb(137, 224, 81),
    },
    TypeIcon {
        extensions: &["sql", "db"],
        glyph: "\u{e706}",
        color: Color::Rgb(227, 140, 0),
    },
    TypeIcon {
        extensions: &["sqlite", "sqlite3"],
        glyph: "\u{e7c4}",
        color: Color::Rgb(0, 112, 192),
    },
    TypeIcon {
        extensions: &["lua"],
        glyph: "\u{e826}",
        color: Color::Rgb(0, 0, 128),
    },
    TypeIcon {
        extensions: &["dart"],
        glyph: "\u{e798}",
        color: Color::Rgb(0, 180, 171),
    },
    TypeIcon {
        extensions: &["scala"],
        glyph: "\u{e737}",
        color: Color::Rgb(220, 50, 47),
    },
    TypeIcon {
        extensions: &["hs"],
        glyph: "\u{e777}",
        color: Color::Rgb(94, 80, 134),
    },
    TypeIcon {
        extensions: &["ex", "exs"],
        glyph: "\u{e7cd}",
        color: Color::Rgb(107, 74, 138),
    },
    TypeIcon {
        extensions: &["erl", "hrl"],
        glyph: "\u{e7b1}",
        color: Color::Rgb(184, 57, 153),
    },
    TypeIcon {
        extensions: &["zig"],
        glyph: "\u{e8ef}",
        color: Color::Rgb(248, 165, 50),
    },
    TypeIcon {
        extensions: &["vue"],
        glyph: "\u{e8dc}",
        color: Color::Rgb(65, 184, 131),
    },
    TypeIcon {
        extensions: &["txt", "log"],
        glyph: "\u{f15c}",
        color: Color::Rgb(169, 183, 198),
    },
    TypeIcon {
        extensions: &["pdf"],
        glyph: "\u{f1c1}",
        color: Color::Rgb(236, 28, 36),
    },
    TypeIcon {
        extensions: &[
            "png", "jpg", "jpeg", "gif", "webp", "bmp", "ico", "tif", "tiff", "avif",
        ],
        glyph: "\u{f1c5}",
        color: Color::Rgb(160, 116, 196),
    },
    TypeIcon {
        extensions: &["zip", "tar", "gz", "tgz", "bz2", "xz", "zst", "7z", "rar"],
        glyph: "\u{f1c6}",
        color: Color::Rgb(236, 165, 23),
    },
    TypeIcon {
        extensions: &["mp3", "wav", "flac", "ogg", "m4a", "aac", "opus"],
        glyph: "\u{f1c7}",
        color: Color::Rgb(0, 175, 244),
    },
    TypeIcon {
        extensions: &["mp4", "mkv", "mov", "webm", "avi", "m4v"],
        glyph: "\u{f1c8}",
        color: Color::Rgb(253, 151, 31),
    },
];

struct SpecialIcon {
    names: &'static [&'static str],
    glyph: &'static str,
    color: Color,
}

/// Whole-name matches for files that have no useful extension.
const SPECIALS: &[SpecialIcon] = &[
    SpecialIcon {
        names: &[".gitignore", ".gitattributes", ".gitmodules", ".gitkeep"],
        glyph: "\u{e702}",
        color: Color::Rgb(241, 78, 50),
    },
    SpecialIcon {
        names: &["dockerfile", "containerfile"],
        glyph: "\u{e7b0}",
        color: Color::Rgb(36, 150, 237),
    },
    SpecialIcon {
        names: &["cargo.toml", "cargo.lock"],
        glyph: "\u{e7a8}",
        color: Color::Rgb(222, 165, 132),
    },
    SpecialIcon {
        names: &["package.json", ".npmrc"],
        glyph: "\u{e71e}",
        color: Color::Rgb(203, 56, 55),
    },
    SpecialIcon {
        names: &["yarn.lock"],
        glyph: "\u{e8ec}",
        color: Color::Rgb(44, 142, 187),
    },
    SpecialIcon {
        names: &["pnpm-lock.yaml", ".pnpmfile.cjs"],
        glyph: "\u{e865}",
        color: Color::Rgb(246, 146, 0),
    },
    SpecialIcon {
        names: &["makefile", "justfile"],
        glyph: "\u{f013}",
        color: Color::Rgb(156, 66, 33),
    },
    SpecialIcon {
        names: &["license", "licence", "copying"],
        glyph: "\u{f15c}",
        color: Color::Rgb(169, 183, 198),
    },
];

/// Icon and colour for a file name. `None` means the caller should use its
/// normal dim colour.
pub fn file_icon(name: &str, style: IconStyle) -> (&'static str, Option<Color>) {
    if style == IconStyle::Unicode {
        return (FALLBACK_UNICODE, None);
    }

    for special in SPECIALS {
        if special
            .names
            .iter()
            .any(|candidate| name.eq_ignore_ascii_case(candidate))
        {
            return (special.glyph, Some(special.color));
        }
    }

    // README and friends are conventionally Markdown.
    let stem = name.split('.').next().unwrap_or(name);
    if stem.eq_ignore_ascii_case("readme") && !name.contains('.') {
        return ("\u{e73e}", Some(Color::Rgb(81, 154, 186)));
    }

    let Some(extension) = extension(name) else {
        return (FALLBACK_NERD, None);
    };
    for kind in TYPES {
        if kind
            .extensions
            .iter()
            .any(|candidate| extension.eq_ignore_ascii_case(candidate))
        {
            return (kind.glyph, Some(kind.color));
        }
    }
    (FALLBACK_NERD, None)
}

/// The extension of `name`, ignoring a leading dot used by hidden files.
fn extension(name: &str) -> Option<&str> {
    let (stem, extension) = name.rsplit_once('.')?;
    (!stem.is_empty() && !extension.is_empty()).then_some(extension)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_extensions_get_their_language_icon() {
        assert_eq!(file_icon("main.py", IconStyle::Nerd).0, "\u{e73c}");
        assert_eq!(file_icon("MAIN.PY", IconStyle::Nerd).0, "\u{e73c}");
        assert_eq!(file_icon("lib.rs", IconStyle::Nerd).0, "\u{e7a8}");
        assert_eq!(file_icon("README.md", IconStyle::Nerd).0, "\u{e73e}");
        assert_eq!(file_icon("Cargo.toml", IconStyle::Nerd).0, "\u{e7a8}");
        assert_eq!(file_icon(".gitignore", IconStyle::Nerd).0, "\u{e702}");
    }

    #[test]
    fn unrecognised_files_fall_back_to_the_plain_file_icon() {
        assert_eq!(file_icon("notes.xyz", IconStyle::Nerd).0, FALLBACK_NERD);
        assert_eq!(file_icon("LICENSE", IconStyle::Nerd).0, "\u{f15c}");
        assert_eq!(file_icon(".bashrc", IconStyle::Nerd).0, FALLBACK_NERD);
    }

    #[test]
    fn hidden_files_with_dots_are_not_mistaken_for_extensions() {
        assert_eq!(extension(".gitignore"), None);
        assert_eq!(extension("archive.tar.gz"), Some("gz"));
        assert_eq!(extension("README"), None);
    }

    #[test]
    fn unicode_style_always_uses_one_generic_glyph() {
        assert_eq!(file_icon("main.py", IconStyle::Unicode).0, FALLBACK_UNICODE);
        assert_eq!(
            file_icon("archive.zip", IconStyle::Unicode).0,
            FALLBACK_UNICODE
        );
        assert_eq!(unicode_width::UnicodeWidthStr::width(FALLBACK_UNICODE), 1);
    }
}
