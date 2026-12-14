//! A small, dependency-free syntax highlighter for the file viewer.
//!
//! It is intentionally approximate: keywords, comments, strings, numbers and a
//! few Markdown constructs are enough to make source files readable without
//! pulling in a full parser or a large grammar dependency.

use std::mem;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TokenKind {
    Plain,
    Keyword,
    Type,
    Function,
    String,
    Number,
    Comment,
    Constant,
    Property,
    Heading,
    Emphasis,
    Link,
    Code,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Language {
    Plain,
    Rust,
    Markdown,
    Toml,
    Json,
    Yaml,
    Python,
    JavaScript,
    TypeScript,
    Shell,
    C,
    Cpp,
    Go,
}

impl Language {
    pub fn from_path(path: &str) -> Self {
        let name = path.rsplit('/').next().unwrap_or(path);
        let name = name.rsplit('\\').next().unwrap_or(name);
        let lower = name.to_ascii_lowercase();
        if matches!(lower.as_str(), "makefile" | "dockerfile" | "justfile") {
            return Language::Shell;
        }
        let extension = lower.rsplit_once('.').map(|(_, ext)| ext).unwrap_or("");
        Language::from_extension(extension).unwrap_or(Language::Plain)
    }

    fn from_extension(extension: &str) -> Option<Language> {
        match extension {
            "rs" => Some(Language::Rust),
            "md" | "markdown" | "mdx" => Some(Language::Markdown),
            "toml" => Some(Language::Toml),
            "json" | "jsonc" => Some(Language::Json),
            "yaml" | "yml" => Some(Language::Yaml),
            "py" | "pyi" => Some(Language::Python),
            "js" | "mjs" | "cjs" | "jsx" => Some(Language::JavaScript),
            "ts" | "tsx" | "mts" | "cts" => Some(Language::TypeScript),
            "sh" | "bash" | "zsh" => Some(Language::Shell),
            "c" | "h" => Some(Language::C),
            "cc" | "cpp" | "cxx" | "hpp" | "hh" | "hxx" => Some(Language::Cpp),
            "go" => Some(Language::Go),
            _ => None,
        }
    }

    fn from_tag(tag: &str) -> Option<Language> {
        match tag.to_ascii_lowercase().as_str() {
            "c++" | "cplusplus" => Some(Language::Cpp),
            "golang" => Some(Language::Go),
            "javascript" => Some(Language::JavaScript),
            "typescript" => Some(Language::TypeScript),
            "python" => Some(Language::Python),
            "shell" | "console" => Some(Language::Shell),
            "rust" => Some(Language::Rust),
            other => Language::from_extension(other),
        }
    }

    fn line_comment(self) -> Option<&'static str> {
        match self {
            Language::Rust
            | Language::C
            | Language::Cpp
            | Language::Go
            | Language::JavaScript
            | Language::TypeScript => Some("//"),
            Language::Python | Language::Shell | Language::Toml | Language::Yaml => Some("#"),
            _ => None,
        }
    }

    fn block_comment(self) -> Option<(&'static str, &'static str)> {
        match self {
            Language::Rust
            | Language::C
            | Language::Cpp
            | Language::Go
            | Language::JavaScript
            | Language::TypeScript => Some(("/*", "*/")),
            _ => None,
        }
    }

    fn quotes(self) -> &'static [char] {
        match self {
            Language::Rust | Language::C | Language::Cpp => &['"', '\''],
            Language::Go
            | Language::Python
            | Language::JavaScript
            | Language::TypeScript
            | Language::Shell => &['"', '\'', '`'],
            Language::Toml | Language::Yaml => &['"', '\''],
            Language::Json => &['"'],
            _ => &[],
        }
    }

    fn single_quote_is_char(self) -> bool {
        matches!(
            self,
            Language::Rust | Language::C | Language::Cpp | Language::Go
        )
    }

    fn is_key_language(self) -> bool {
        matches!(self, Language::Toml | Language::Json | Language::Yaml)
    }

    fn uppercase_types(self) -> bool {
        matches!(
            self,
            Language::Rust
                | Language::C
                | Language::Cpp
                | Language::JavaScript
                | Language::TypeScript
        )
    }

    fn keywords(self) -> &'static [&'static str] {
        match self {
            Language::Rust => &[
                "as", "async", "await", "break", "const", "continue", "crate", "dyn", "else",
                "enum", "extern", "fn", "for", "if", "impl", "in", "let", "loop", "match", "mod",
                "move", "mut", "pub", "ref", "return", "self", "static", "struct", "super",
                "trait", "type", "unsafe", "use", "where", "while", "yield",
            ],
            Language::Python => &[
                "and", "as", "assert", "async", "await", "break", "class", "continue", "def",
                "del", "elif", "else", "except", "finally", "for", "from", "global", "if",
                "import", "in", "is", "lambda", "nonlocal", "not", "or", "pass", "raise", "return",
                "try", "while", "with", "yield", "match", "case", "self",
            ],
            Language::JavaScript => &[
                "async",
                "await",
                "break",
                "case",
                "catch",
                "class",
                "const",
                "continue",
                "debugger",
                "default",
                "delete",
                "do",
                "else",
                "export",
                "extends",
                "finally",
                "for",
                "from",
                "function",
                "get",
                "if",
                "import",
                "in",
                "instanceof",
                "let",
                "new",
                "of",
                "return",
                "set",
                "static",
                "super",
                "switch",
                "this",
                "throw",
                "try",
                "typeof",
                "var",
                "void",
                "while",
                "with",
                "yield",
            ],
            Language::TypeScript => &[
                "abstract",
                "as",
                "asserts",
                "async",
                "await",
                "break",
                "case",
                "catch",
                "class",
                "const",
                "continue",
                "debugger",
                "declare",
                "default",
                "delete",
                "do",
                "else",
                "enum",
                "export",
                "extends",
                "finally",
                "for",
                "from",
                "function",
                "get",
                "if",
                "implements",
                "import",
                "in",
                "infer",
                "instanceof",
                "interface",
                "is",
                "keyof",
                "let",
                "namespace",
                "new",
                "of",
                "private",
                "protected",
                "public",
                "readonly",
                "return",
                "satisfies",
                "set",
                "static",
                "super",
                "switch",
                "this",
                "throw",
                "try",
                "type",
                "typeof",
                "var",
                "void",
                "while",
                "with",
                "yield",
            ],
            Language::Shell => &[
                "if", "then", "elif", "else", "fi", "for", "in", "do", "done", "while", "until",
                "case", "esac", "function", "select", "time", "return", "break", "continue",
                "local", "export", "readonly", "declare", "unset", "shift", "source", "alias",
            ],
            Language::C => &[
                "auto", "break", "case", "const", "continue", "default", "do", "else", "enum",
                "extern", "for", "goto", "if", "inline", "register", "restrict", "return",
                "sizeof", "static", "struct", "switch", "typedef", "union", "volatile", "while",
            ],
            Language::Cpp => &[
                "alignas",
                "alignof",
                "and",
                "and_eq",
                "asm",
                "auto",
                "bitand",
                "bitor",
                "bool",
                "break",
                "case",
                "catch",
                "char",
                "class",
                "compl",
                "const",
                "constexpr",
                "const_cast",
                "continue",
                "decltype",
                "default",
                "delete",
                "do",
                "double",
                "dynamic_cast",
                "else",
                "enum",
                "explicit",
                "export",
                "extern",
                "float",
                "for",
                "friend",
                "goto",
                "if",
                "inline",
                "int",
                "long",
                "mutable",
                "namespace",
                "new",
                "noexcept",
                "not",
                "not_eq",
                "operator",
                "or",
                "or_eq",
                "private",
                "protected",
                "public",
                "register",
                "reinterpret_cast",
                "return",
                "short",
                "signed",
                "sizeof",
                "static",
                "static_assert",
                "static_cast",
                "struct",
                "switch",
                "template",
                "this",
                "throw",
                "try",
                "typedef",
                "typeid",
                "typename",
                "union",
                "unsigned",
                "using",
                "virtual",
                "void",
                "volatile",
                "wchar_t",
                "while",
                "xor",
                "xor_eq",
            ],
            Language::Go => &[
                "break",
                "case",
                "chan",
                "const",
                "continue",
                "default",
                "defer",
                "else",
                "fallthrough",
                "for",
                "func",
                "go",
                "goto",
                "if",
                "import",
                "interface",
                "map",
                "package",
                "range",
                "return",
                "select",
                "struct",
                "switch",
                "type",
                "var",
            ],
            _ => &[],
        }
    }

    fn types(self) -> &'static [&'static str] {
        match self {
            Language::Rust => &[
                "bool", "char", "str", "i8", "i16", "i32", "i64", "i128", "isize", "u8", "u16",
                "u32", "u64", "u128", "usize", "f32", "f64", "String", "Vec", "Option", "Result",
                "Box", "Rc", "Arc", "Cell", "RefCell", "HashMap", "HashSet", "BTreeMap",
                "BTreeSet", "Path", "PathBuf", "Cow", "Mutex", "Duration", "Instant",
            ],
            Language::C => &[
                "char", "double", "float", "int", "long", "short", "signed", "size_t", "ssize_t",
                "unsigned", "void", "FILE",
            ],
            Language::Cpp => &[
                "bool", "char", "double", "float", "int", "long", "short", "size_t", "string",
                "u8", "u16", "u32", "u64", "unsigned", "void", "wchar_t",
            ],
            Language::Go => &[
                "any",
                "bool",
                "byte",
                "complex64",
                "complex128",
                "error",
                "float32",
                "float64",
                "int",
                "int8",
                "int16",
                "int32",
                "int64",
                "rune",
                "string",
                "uint",
                "uint8",
                "uint16",
                "uint32",
                "uint64",
                "uintptr",
            ],
            Language::Python => &[
                "bytes",
                "dict",
                "float",
                "frozenset",
                "int",
                "list",
                "object",
                "set",
                "str",
                "tuple",
            ],
            Language::JavaScript | Language::TypeScript => &[
                "any", "Array", "bigint", "boolean", "Map", "never", "number", "object", "Partial",
                "Promise", "Readonly", "Record", "Set", "string", "symbol", "unknown", "void",
            ],
            _ => &[],
        }
    }

    fn constants(self) -> &'static [&'static str] {
        match self {
            Language::Rust => &["true", "false"],
            Language::Python | Language::Toml | Language::Json => {
                &["True", "False", "None", "true", "false", "null"]
            }
            Language::JavaScript | Language::TypeScript => {
                &["true", "false", "null", "undefined", "NaN", "Infinity"]
            }
            Language::Shell => &["true", "false"],
            Language::C | Language::Cpp => &["NULL", "nullptr", "true", "false"],
            Language::Go => &["true", "false", "nil", "iota"],
            Language::Yaml => &["true", "false", "null", "yes", "no"],
            _ => &[],
        }
    }
}

/// Stateful highlighter; block comments and Markdown fences carry over lines.
#[derive(Debug, Clone)]
pub struct Highlighter {
    language: Language,
    in_block_comment: bool,
    in_fence: bool,
    fence: Option<Box<Highlighter>>,
}

impl Highlighter {
    pub fn new(path: &str) -> Self {
        Self::for_language(Language::from_path(path))
    }

    fn for_language(language: Language) -> Self {
        Self {
            language,
            in_block_comment: false,
            in_fence: false,
            fence: None,
        }
    }

    pub fn language(&self) -> Language {
        self.language
    }

    pub fn highlight(&mut self, line: &str) -> Vec<(TokenKind, String)> {
        match self.language {
            Language::Plain => vec![(TokenKind::Plain, line.to_string())],
            Language::Markdown => self.markdown(line),
            _ => self.code(line),
        }
    }

    fn code(&mut self, line: &str) -> Vec<(TokenKind, String)> {
        let chars: Vec<char> = line.chars().collect();
        let mut emitter = Emitter::new();
        let language = self.language;
        let block = language.block_comment();
        let line_comment = language.line_comment();
        let quotes = language.quotes();
        let key_language = language.is_key_language();
        let mut index = 0usize;

        if language == Language::Toml {
            let trimmed = line.trim_start();
            if trimmed.starts_with('[') {
                // `trim_start` can drop multi-byte whitespace (a full-width
                // space, an NBSP), so count characters rather than bytes.
                let indent = line.chars().count() - trimmed.chars().count();
                push(&mut emitter, &chars[..indent], TokenKind::Plain);
                push(&mut emitter, &chars[indent..], TokenKind::Property);
                return emitter.finish();
            }
        }

        if self.in_block_comment {
            let end = block.map(|(_, end)| end).unwrap_or("");
            if let Some(position) = find(&chars, 0, end) {
                let stop = position + end.chars().count();
                push(&mut emitter, &chars[..stop], TokenKind::Comment);
                self.in_block_comment = false;
                index = stop;
            } else {
                push(&mut emitter, &chars, TokenKind::Comment);
                return emitter.finish();
            }
        }

        while index < chars.len() {
            if let Some((start, end)) = block
                && starts_with(&chars, index, start)
            {
                let inner = index + start.chars().count();
                if let Some(position) = find(&chars, inner, end) {
                    let stop = position + end.chars().count();
                    push(&mut emitter, &chars[index..stop], TokenKind::Comment);
                    index = stop;
                } else {
                    push(&mut emitter, &chars[index..], TokenKind::Comment);
                    self.in_block_comment = true;
                    index = chars.len();
                }
                continue;
            }

            if let Some(marker) = line_comment
                && starts_with(&chars, index, marker)
            {
                push(&mut emitter, &chars[index..], TokenKind::Comment);
                break;
            }

            let ch = chars[index];

            let quoted = quotes.contains(&ch)
                && !(ch == '\''
                    && language.single_quote_is_char()
                    && !is_char_literal(&chars, index));
            if quoted {
                let stop = scan_string(&chars, index, ch);
                let kind = if key_language && follows_assignment(language, &chars, stop) {
                    TokenKind::Property
                } else {
                    TokenKind::String
                };
                push(&mut emitter, &chars[index..stop], kind);
                index = stop;
                continue;
            }

            if ch.is_ascii_digit() && (index == 0 || !is_ident_char(chars[index - 1])) {
                let stop = scan_number(&chars, index);
                push(&mut emitter, &chars[index..stop], TokenKind::Number);
                index = stop;
                continue;
            }

            if is_ident_start(ch) {
                let mut stop = index + 1;
                while stop < chars.len() && is_ident_char(chars[stop]) {
                    stop += 1;
                }
                let word: String = chars[index..stop].iter().collect();
                let kind = classify(language, &word, &chars, stop, key_language);
                push(&mut emitter, &chars[index..stop], kind);
                index = stop;
                continue;
            }

            emitter.push(ch, TokenKind::Plain);
            index += 1;
        }

        emitter.finish()
    }

    fn markdown(&mut self, line: &str) -> Vec<(TokenKind, String)> {
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            if self.in_fence {
                self.in_fence = false;
                self.fence = None;
            } else {
                self.in_fence = true;
                let info = trimmed[3..].trim();
                let tag = info
                    .split(|ch: char| ch == ',' || ch.is_whitespace())
                    .next()
                    .unwrap_or("");
                self.fence = Language::from_tag(tag)
                    .filter(|language| *language != Language::Markdown)
                    .map(|language| Box::new(Highlighter::for_language(language)));
            }
            return vec![(TokenKind::Code, line.to_string())];
        }
        if self.in_fence {
            if let Some(fence) = self.fence.as_mut() {
                return fence.highlight(line);
            }
            return vec![(TokenKind::Code, line.to_string())];
        }
        if trimmed.is_empty() {
            return vec![(TokenKind::Plain, line.to_string())];
        }

        let mut out = Vec::new();
        let indent = line.len() - trimmed.len();
        if indent > 0 {
            out.push((TokenKind::Plain, line[..indent].to_string()));
        }

        let first = trimmed.chars().next().unwrap_or(' ');
        if matches!(first, '-' | '*' | '_') && is_horizontal_rule(trimmed, first) {
            out.push((TokenKind::Comment, trimmed.to_string()));
            return out;
        }

        let hashes = trimmed.chars().take_while(|ch| *ch == '#').count();
        if (1..=6).contains(&hashes) && trimmed.chars().nth(hashes) == Some(' ') {
            out.push((TokenKind::Heading, trimmed.to_string()));
            return out;
        }

        if trimmed.starts_with('>') {
            out.push((TokenKind::Comment, trimmed.to_string()));
            return out;
        }

        if let Some(marker) = list_marker(trimmed) {
            out.push((TokenKind::Keyword, trimmed.chars().take(marker).collect()));
            out.extend(inline(
                trimmed.chars().skip(marker).collect::<String>().as_str(),
            ));
            return out;
        }

        out.extend(inline(trimmed));
        out
    }
}

fn classify(
    language: Language,
    word: &str,
    chars: &[char],
    stop: usize,
    key_language: bool,
) -> TokenKind {
    if key_language && follows_assignment(language, chars, stop) {
        return TokenKind::Property;
    }
    if language.keywords().contains(&word) {
        return TokenKind::Keyword;
    }
    if language.types().contains(&word) {
        return TokenKind::Type;
    }
    if language.constants().contains(&word) {
        return TokenKind::Constant;
    }
    if next_non_space(chars, stop) == Some('(') {
        return TokenKind::Function;
    }
    if language == Language::Rust && next_non_space(chars, stop) == Some('!') {
        return TokenKind::Function;
    }
    if language.uppercase_types() && word.chars().next().is_some_and(|ch| ch.is_uppercase()) {
        return TokenKind::Type;
    }
    TokenKind::Plain
}

fn follows_assignment(language: Language, chars: &[char], index: usize) -> bool {
    match next_non_space(chars, index) {
        Some(':') => matches!(language, Language::Json | Language::Yaml),
        Some('=') => language == Language::Toml,
        _ => false,
    }
}

fn inline(text: &str) -> Vec<(TokenKind, String)> {
    let chars: Vec<char> = text.chars().collect();
    let mut emitter = Emitter::new();
    let mut index = 0usize;

    while index < chars.len() {
        let ch = chars[index];

        if ch == '`'
            && let Some(position) = find(&chars, index + 1, "`")
        {
            let stop = position + 1;
            push(&mut emitter, &chars[index..stop], TokenKind::Code);
            index = stop;
            continue;
        }

        if ch == '['
            && let Some(close) = find(&chars, index + 1, "]")
            && chars.get(close + 1) == Some(&'(')
            && let Some(end) = find(&chars, close + 2, ")")
        {
            let stop = end + 1;
            push(&mut emitter, &chars[index..stop], TokenKind::Link);
            index = stop;
            continue;
        }

        if (ch == '*' || ch == '_') && !is_escaped(&chars, index) {
            let width = if chars.get(index + 1) == Some(&ch) {
                2
            } else {
                1
            };
            let marker: String = std::iter::repeat_n(ch, width).collect();
            if let Some(position) = find(&chars, index + width, &marker)
                && position > index + width
            {
                let stop = position + width;
                push(&mut emitter, &chars[index..stop], TokenKind::Emphasis);
                index = stop;
                continue;
            }
        }

        emitter.push(ch, TokenKind::Plain);
        index += 1;
    }

    emitter.finish()
}

fn is_horizontal_rule(text: &str, marker: char) -> bool {
    let mut count = 0usize;
    for ch in text.chars() {
        if ch == marker {
            count += 1;
        } else if !ch.is_whitespace() {
            return false;
        }
    }
    count >= 3
}

fn list_marker(text: &str) -> Option<usize> {
    let chars: Vec<char> = text.chars().collect();
    if chars.len() >= 2 && matches!(chars[0], '-' | '*' | '+') && chars[1] == ' ' {
        return Some(2);
    }
    let digits = chars.iter().take_while(|ch| ch.is_ascii_digit()).count();
    if digits > 0 && chars.get(digits) == Some(&'.') && chars.get(digits + 1) == Some(&' ') {
        return Some(digits + 2);
    }
    None
}

fn is_escaped(chars: &[char], index: usize) -> bool {
    index > 0 && chars[index - 1] == '\\'
}

fn is_char_literal(chars: &[char], start: usize) -> bool {
    if chars.get(start + 1) == Some(&'\\') {
        chars.get(start + 3) == Some(&'\'')
    } else {
        chars.get(start + 2) == Some(&'\'')
    }
}

fn scan_string(chars: &[char], start: usize, quote: char) -> usize {
    let mut index = start + 1;
    while index < chars.len() {
        if chars[index] == '\\' {
            index += 2;
        } else if chars[index] == quote {
            return index + 1;
        } else {
            index += 1;
        }
    }
    chars.len()
}

fn scan_number(chars: &[char], start: usize) -> usize {
    let mut index = start;
    if chars[start] == '0'
        && matches!(
            chars.get(start + 1),
            Some(&'x' | &'X' | &'b' | &'B' | &'o' | &'O')
        )
    {
        index += 2;
        while index < chars.len() && (chars[index].is_ascii_hexdigit() || chars[index] == '_') {
            index += 1;
        }
    } else {
        while index < chars.len() && (chars[index].is_ascii_digit() || chars[index] == '_') {
            index += 1;
        }
        if chars.get(index) == Some(&'.') && chars.get(index + 1).is_some_and(char::is_ascii_digit)
        {
            index += 1;
            while index < chars.len() && (chars[index].is_ascii_digit() || chars[index] == '_') {
                index += 1;
            }
        }
        if matches!(chars.get(index), Some(&'e' | &'E')) {
            index += 1;
            if matches!(chars.get(index), Some(&'+' | &'-')) {
                index += 1;
            }
            while index < chars.len() && chars[index].is_ascii_digit() {
                index += 1;
            }
        }
    }
    while index < chars.len() && (chars[index].is_ascii_alphanumeric() || chars[index] == '_') {
        index += 1;
    }
    index
}

fn is_ident_start(ch: char) -> bool {
    ch.is_alphabetic() || ch == '_'
}

fn is_ident_char(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_'
}

fn next_non_space(chars: &[char], mut index: usize) -> Option<char> {
    while index < chars.len() {
        if !chars[index].is_whitespace() {
            return Some(chars[index]);
        }
        index += 1;
    }
    None
}

fn starts_with(chars: &[char], index: usize, pattern: &str) -> bool {
    pattern
        .chars()
        .enumerate()
        .all(|(offset, ch)| chars.get(index + offset) == Some(&ch))
}

fn find(chars: &[char], start: usize, pattern: &str) -> Option<usize> {
    if pattern.is_empty() {
        return None;
    }
    let mut index = start;
    while index < chars.len() {
        if starts_with(chars, index, pattern) {
            return Some(index);
        }
        index += 1;
    }
    None
}

fn push(emitter: &mut Emitter, chars: &[char], kind: TokenKind) {
    for &ch in chars {
        emitter.push(ch, kind);
    }
}

struct Emitter {
    segments: Vec<(TokenKind, String)>,
    buffer: String,
    kind: TokenKind,
}

impl Emitter {
    fn new() -> Self {
        Self {
            segments: Vec::new(),
            buffer: String::new(),
            kind: TokenKind::Plain,
        }
    }

    fn push(&mut self, ch: char, kind: TokenKind) {
        if kind != self.kind {
            self.flush();
            self.kind = kind;
        }
        self.buffer.push(ch);
    }

    fn flush(&mut self) {
        if !self.buffer.is_empty() {
            self.segments.push((self.kind, mem::take(&mut self.buffer)));
        }
    }

    fn finish(mut self) -> Vec<(TokenKind, String)> {
        self.flush();
        self.segments
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn highlight(path: &str, text: &str) -> Vec<(TokenKind, String)> {
        let mut highlighter = Highlighter::new(path);
        let mut tokens = Vec::new();
        for line in text.split('\n') {
            tokens.extend(highlighter.highlight(line));
        }
        tokens
    }

    fn text_of(tokens: &[(TokenKind, String)], kind: TokenKind) -> Vec<String> {
        tokens
            .iter()
            .filter(|(token_kind, _)| *token_kind == kind)
            .map(|(_, text)| text.trim().to_string())
            .collect()
    }

    #[test]
    fn detects_languages_from_paths() {
        assert_eq!(Language::from_path("src/main.rs"), Language::Rust);
        assert_eq!(Language::from_path("README.md"), Language::Markdown);
        assert_eq!(Language::from_path("Cargo.toml"), Language::Toml);
        assert_eq!(Language::from_path("a/b/c.tsx"), Language::TypeScript);
        assert_eq!(Language::from_path("Makefile"), Language::Shell);
        assert_eq!(Language::from_path("notes.txt"), Language::Plain);
    }

    #[test]
    fn highlights_rust_keywords_strings_and_comments() {
        let tokens = highlight(
            "main.rs",
            "fn main() {\n    let name = \"og\"; // start\n}\n",
        );
        assert!(text_of(&tokens, TokenKind::Keyword).contains(&"fn".to_string()));
        assert!(text_of(&tokens, TokenKind::Keyword).contains(&"let".to_string()));
        assert_eq!(
            text_of(&tokens, TokenKind::String),
            vec!["\"og\"".to_string()]
        );
        assert!(text_of(&tokens, TokenKind::Comment)[0].contains("start"));
    }

    #[test]
    fn carries_block_comments_across_lines() {
        let tokens = highlight("main.rs", "/* one\nstill comment */ let x = 1;");
        let comments = text_of(&tokens, TokenKind::Comment);
        assert_eq!(comments.len(), 2);
        assert_eq!(comments[1], "still comment */");
        assert!(
            tokens
                .iter()
                .any(|(kind, text)| *kind == TokenKind::Number && text == "1")
        );
    }

    #[test]
    fn highlights_markdown_headings_fences_and_inline_code() {
        let tokens = highlight(
            "README.md",
            "# Title\n\nUse `og` here.\n```\nlet x = 1;\n```\n",
        );
        assert_eq!(text_of(&tokens, TokenKind::Heading), vec!["# Title"]);
        // Inline code and the fenced block are both Code tokens.
        let code = text_of(&tokens, TokenKind::Code);
        assert!(code.contains(&"`og`".to_string()));
        assert!(code.iter().any(|text| text.contains("let x = 1")));
    }

    #[test]
    fn markdown_fences_use_the_tagged_language() {
        let tokens = highlight("README.md", "```rust\nfn main() {}\n```");
        assert!(text_of(&tokens, TokenKind::Keyword).contains(&"fn".to_string()));
    }

    #[test]
    fn highlights_toml_keys_as_properties() {
        let tokens = highlight("Cargo.toml", "name = \"ongit\"\nversion = \"0.5.0\"");
        assert_eq!(
            text_of(&tokens, TokenKind::Property),
            vec!["name", "version"]
        );
    }

    #[test]
    fn toml_table_headers_are_properties() {
        let tokens = highlight("Cargo.toml", "[dependencies.anyhow]\nversion = \"1\"");
        assert!(tokens
            .iter()
            .any(|(kind, text)| *kind == TokenKind::Property && text == "[dependencies.anyhow]"));
    }

    #[test]
    fn unknown_languages_stay_plain() {
        let tokens = highlight("notes.txt", "fn let 123");
        assert_eq!(tokens.len(), 1);
        assert_eq!(tokens[0].0, TokenKind::Plain);
    }

    #[test]
    fn toml_table_headers_survive_full_width_indentation() {
        // `trim_start` strips multi-byte whitespace; counting bytes here used
        // to slice past the end of the character vector.
        let tokens = highlight("Cargo.toml", "\u{3000}\u{3000}\u{3000}[deps]\n");
        let text: String = tokens.iter().map(|(_, text)| text.as_str()).collect();
        assert_eq!(text, "\u{3000}\u{3000}\u{3000}[deps]");
        assert_eq!(text_of(&tokens, TokenKind::Property), vec!["[deps]"]);
    }
}
