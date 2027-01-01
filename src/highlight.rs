//! Colors for code. One small reader for all languages: comments, texts, numbers, and the words of the language.
//! It reads a line in a few microseconds, so only what you see is ever read.

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Class {
    Comment,
    String,
    Number,
    Keyword,
    Name,
}

pub struct Language {
    line: &'static [&'static str],
    block: Option<(&'static str, &'static str)>,
    quotes: &'static str,
    /// Texts that go over several lines: """ and '''
    triple: bool,
    words: &'static str,
    any_case: bool,
    way: Way,
}

#[derive(PartialEq, Clone, Copy)]
enum Way {
    Code,
    Data,
    Tags,
    Diff,
    Marks,
}

const C: &str = "auto break case char const constexpr consteval continue default do double else enum extern float for goto if inline int long register return short \
    signed sizeof static struct switch typedef union unsigned void volatile while bool true false nullptr NULL class public private protected virtual override final \
    template typename namespace using new delete this throw try catch operator friend explicit mutable noexcept static_assert include define ifdef ifndef endif undef pragma \
    size_t uint8_t uint16_t uint32_t uint64_t int8_t int16_t int32_t int64_t concept requires co_await co_return co_yield";
const RUST: &str = "as async await break const continue crate dyn else enum extern false fn for if impl in let loop match mod move mut pub ref return self Self static \
    struct super trait true type unsafe use where while union i8 i16 i32 i64 i128 isize u8 u16 u32 u64 u128 usize f32 f64 bool char str String Vec Option Result Some None Ok Err Box";
const JS: &str = "abstract any as async await boolean break case catch class const continue debugger declare default delete do else enum export extends false finally for from \
    function get if implements import in infer instanceof interface is keyof let module namespace never new null number of package private protected public readonly return \
    satisfies set static string super switch symbol this throw true try type typeof undefined unknown var void while with yield";
const PYTHON: &str = "and as assert async await break case class continue def del elif else except False finally for from global if import in is lambda match None nonlocal not or \
    pass raise return self True try type while with yield print len range str int float bool list dict set tuple";
const JAVA: &str = "abstract as assert base bool boolean break byte case catch char checked class companion const constructor continue data decimal def default delegate do double else enum \
    event explicit extends extern false final finally fixed float for foreach fun func get global goto if implements implicit import in init inner instanceof int interface internal is \
    lateinit let lock long namespace native new null object of open operator out override package params partial private protected public readonly record ref return sbyte sealed set short \
    sizeof static string struct super suspend switch synchronized this throw throws transient true try typeof uint ulong unsafe ushort using val var virtual void volatile when where while yield async await \
    guard defer extension protocol self Self nil mutating some any actor associatedtype typealias String Int late required mixin show hide trait with";
const GO: &str = "break case chan const continue default defer else fallthrough for func go goto if import interface map package range return select struct switch type var true false nil \
    string int int8 int16 int32 int64 uint uint8 uint16 uint32 uint64 byte rune float32 float64 bool error any make len append fn pub comptime try catch orelse errdefer usingnamespace test let mut proc";
const RUBY: &str = "alias and begin break case class def defined do else elsif end ensure false for if in module next nil not or redo rescue retry return self super then true undef unless until \
    when while yield require attr_accessor attr_reader puts defmodule defp fn use import receive after raise cond quote macro function local repeat elseif continue export type goto";
const SHELL: &str = "if then else elif fi for while until do done case esac in function return exit export local readonly declare set unset shift source echo cd alias trap break continue select \
    param begin process end foreach switch try catch finally throw elseif filter trap class enum using rem goto call setlocal endlocal exist errorlevel not defined pause start copy del";
const SQL: &str = "select from where insert into values update set delete create table drop alter add column index view join left right inner outer full on as and or not null is in between like \
    order by group having limit offset union all distinct case when then else end primary key foreign references default constraint unique check exists begin commit rollback transaction int integer \
    varchar text boolean date timestamp decimal serial if replace function returns return declare trigger procedure with recursive";
const CSS: &str = "important media import keyframes supports font-face root hover active focus before after not nth-child auto none inherit initial unset flex grid block inline absolute relative fixed sticky \
    solid transparent var calc rgb rgba hsl url mixin include extend function return if else each for while use forward";
const DATA: &str = "true false null yes no on off True False None nil";
const MATH: &str = "function end if else elseif for while break return in repeat until next TRUE FALSE NULL NA library require begin struct module using import export const local global let do try catch true false \
    data deriving instance where case of type class then newtype infixl infixr match with rec fun val open module sig effect subroutine program integer real implicit none call procedure var unit uses";

fn code(
    line: &'static [&'static str],
    block: Option<(&'static str, &'static str)>,
    quotes: &'static str,
    triple: bool,
    words: &'static str,
) -> Language {
    Language { line, block, quotes, triple, words, any_case: false, way: Way::Code }
}

pub fn language(name: &str) -> Option<Language> {
    let lower = name.to_lowercase();
    let ext = lower.rsplit('.').next().unwrap_or("");
    let c = Some(("/*", "*/"));
    Some(match ext {
        "c" | "h" | "cpp" | "cc" | "cxx" | "hpp" | "hh" | "glsl" | "hlsl" | "wgsl" | "vert" | "frag" | "shader"
        | "ino" | "m" | "mm" => code(&["//"], c, "\"'", false, C),
        "rs" => code(&["//"], c, "\"", false, RUST),
        "js" | "mjs" | "cjs" | "ts" | "tsx" | "jsx" | "vue" | "svelte" | "astro" => code(&["//"], c, "\"'`", false, JS),
        "py" | "pyw" | "pyi" | "gd" => code(&["#"], None, "\"'", true, PYTHON),
        "java" | "cs" | "kt" | "kts" | "swift" | "dart" | "scala" | "groovy" | "gradle" | "php" | "proto" | "fx" => {
            code(&["//"], c, "\"'", true, JAVA)
        }
        "go" | "zig" | "v" | "nim" | "odin" => code(&["//"], c, "\"'`", false, GO),
        "rb" | "ex" | "exs" | "gemspec" | "rake" => code(&["#"], None, "\"'", false, RUBY),
        "lua" | "luau" => code(&["--"], Some(("--[[", "]]")), "\"'", false, RUBY),
        "sh" | "bash" | "zsh" | "fish" | "makefile" | "make" | "mk" | "dockerfile" | "cmake" | "env" => {
            code(&["#"], None, "\"'", false, SHELL)
        }
        "ps1" | "psm1" | "psd1" => Language { any_case: true, ..code(&["#"], Some(("<#", "#>")), "\"'", false, SHELL) },
        "bat" | "cmd" => Language { any_case: true, ..code(&["::", "rem ", "REM "], None, "\"", false, SHELL) },
        "sql" => Language { any_case: true, ..code(&["--"], c, "'\"", false, SQL) },
        "css" | "scss" | "sass" | "less" => code(&["//"], c, "\"'", false, CSS),
        "r" | "jl" | "tf" | "hcl" | "graphql" => code(&["#"], None, "\"'", true, MATH),
        "hs" | "elm" => code(&["--"], Some(("{-", "-}")), "\"", false, MATH),
        "fs" | "ml" | "pas" => code(&["//"], Some(("(*", "*)")), "\"", false, MATH),
        "clj" | "asm" | "s" | "lisp" | "el" => code(&[";"], None, "\"", false, MATH),
        "tex" | "bib" | "erl" => code(&["%"], None, "", false, ""),
        "vb" | "vbs" | "bas" => Language { any_case: true, ..code(&["'"], None, "\"", false, JAVA) },
        "json" | "jsonc" | "json5" | "ipynb" | "geojson" | "webmanifest" => {
            Language { way: Way::Data, ..code(&["//"], c, "\"", false, DATA) }
        }
        "yml" | "yaml" | "toml" | "ini" | "cfg" | "conf" | "properties" | "editorconfig" | "gitignore"
        | "gitattributes" | "reg" | "inf" | "url" | "desktop" | "lock" | "gitconfig" => {
            Language { way: Way::Data, ..code(&["#", ";"], None, "\"'", false, DATA) }
        }
        "xml" | "html" | "htm" | "xhtml" | "svg" | "xaml" | "plist" | "csproj" | "vcxproj" | "props" | "targets"
        | "resx" | "manifest" | "rss" | "gltf" => {
            Language { way: Way::Tags, ..code(&[], Some(("<!--", "-->")), "\"'", false, "") }
        }
        "diff" | "patch" => Language { way: Way::Diff, ..code(&[], None, "", false, "") },
        "md" | "markdown" | "mdx" | "rst" | "adoc" | "org" => {
            Language { way: Way::Marks, ..code(&[], None, "", false, "") }
        }
        "log" => Language {
            any_case: true,
            ..code(&[], None, "\"", false, "error fail failed fatal exception panic warn warning")
        },
        _ => return None,
    })
}

pub const NORMAL: u8 = 0;
const BLOCK: u8 = 1;
const TRIPLE: u8 = 2;
const TRIPLE_SINGLE: u8 = 3;
const BACKTICK: u8 = 4;
const TAG: u8 = 5;

pub type Parts = Vec<(usize, usize, Class)>;

fn find(b: &[u8], from: usize, what: &str) -> Option<usize> {
    memchr::memmem::find(&b[from.min(b.len())..], what.as_bytes()).map(|i| i + from)
}

impl Language {
    /// Everything that can begin something that goes over several lines.
    pub fn openers(&self) -> Vec<&'static str> {
        if matches!(self.way, Way::Diff | Way::Marks) {
            return vec![];
        }
        let mut all: Vec<_> = self.block.map(|b| b.0).into_iter().collect();
        if self.way == Way::Tags {
            all.push("<");
        }
        if self.triple {
            all.extend(["\"\"\"", "'''"]);
        }
        if self.quotes.contains('`') {
            all.push("`");
        }
        all
    }

    /// What has to come before such a thing ends. Nothing when each line has to be read for it.
    pub fn end_of(&self, state: u8) -> Option<&'static str> {
        (state != NORMAL && state != TAG).then(|| self.long(state).0)
    }

    fn long(&self, state: u8) -> (&'static str, Class) {
        match state {
            BLOCK => (self.block.map_or("*/", |b| b.1), Class::Comment),
            TRIPLE => ("\"\"\"", Class::String),
            TRIPLE_SINGLE => ("'''", Class::String),
            _ => ("`", Class::String),
        }
    }

    /// Reads one line. The number says in what the line before ended, such as a long comment.
    pub fn read(&self, b: &[u8], state: u8, out: &mut Parts) -> u8 {
        self.go::<true>(b, state, out)
    }

    /// Only in what it ends. The words of the language are not looked up, which takes longest.
    pub fn state_after(&self, b: &[u8], state: u8, out: &mut Parts) -> u8 {
        self.go::<false>(b, state, out)
    }

    fn go<const WORDS: bool>(&self, b: &[u8], state: u8, out: &mut Parts) -> u8 {
        match self.way {
            Way::Diff => {
                let c = match b.first() {
                    Some(b'+') => Some(Class::Number),
                    Some(b'-') => Some(Class::String),
                    Some(b'@') => Some(Class::Keyword),
                    _ => None,
                };
                out.extend(c.map(|c| (0, b.len(), c)));
                return NORMAL;
            }
            Way::Marks => {
                let c = match b.first() {
                    Some(b'#') => Some(Class::Keyword),
                    Some(b'>') => Some(Class::Comment),
                    Some(b'`') => Some(Class::String),
                    _ => None,
                };
                out.extend(c.map(|c| (0, b.len(), c)));
                return NORMAL;
            }
            _ => {}
        }
        let mut i = 0;
        let mut state = state;
        while i < b.len() {
            if state != NORMAL && state != TAG {
                let (end, class) = self.long(state);
                match find(b, i, end) {
                    Some(e) => {
                        out.push((i, e + end.len(), class));
                        i = e + end.len();
                        state = NORMAL;
                    }
                    None => {
                        out.push((i, b.len(), class));
                        return state;
                    }
                }
                continue;
            }
            let c = b[i];
            let rest = &b[i..];
            let starts = |s: &str| rest.starts_with(s.as_bytes());
            if (state == NORMAL || self.way != Way::Tags)
                && let Some((s, _)) = self.block.filter(|b| starts(b.0))
            {
                // The end can't be a part of the start.
                let from = i + s.len();
                match find(b, from, self.block.unwrap().1) {
                    Some(e) => {
                        let e = e + self.block.unwrap().1.len();
                        out.push((i, e, Class::Comment));
                        i = e;
                    }
                    None => {
                        out.push((i, b.len(), Class::Comment));
                        return BLOCK;
                    }
                }
                continue;
            }
            if self.way == Way::Tags {
                if state == NORMAL {
                    let Some(t) = memchr::memchr(b'<', rest) else { return NORMAL };
                    if t > 0 {
                        i += t;
                        continue;
                    }
                    let n = rest[1..].iter().take_while(|c| !b" \t>".contains(c) && **c != b'>').count() + 1;
                    out.push((i, i + n, Class::Keyword));
                    (i, state) = (i + n, TAG);
                    continue;
                }
                match c {
                    b'>' => {
                        out.push((i, i + 1, Class::Keyword));
                        (i, state) = (i + 1, NORMAL);
                    }
                    b'"' | b'\'' => {
                        let e = memchr::memchr(c, &b[i + 1..]).map_or(b.len(), |e| i + e + 2);
                        out.push((i, e, Class::String));
                        i = e;
                    }
                    c if c.is_ascii_alphabetic() => {
                        let n = rest.iter().take_while(|c| c.is_ascii_alphanumeric() || b"-_:.".contains(c)).count();
                        out.push((i, i + n, Class::Name));
                        i += n;
                    }
                    _ => i += 1,
                }
                continue;
            }
            let word_before = i > 0 && (b[i - 1].is_ascii_alphanumeric() || b[i - 1] == b'_');
            if self.line.iter().any(|l| {
                starts(l)
                    && !(word_before || (*l == "#" && i > 0 && !b[i - 1].is_ascii_whitespace()))
                    && !(*l == "//" && i > 0 && b[i - 1] == b':')
            }) {
                out.push((i, b.len(), Class::Comment));
                return NORMAL;
            }
            if self.quotes.as_bytes().contains(&c) {
                if self.triple && (starts("\"\"\"") || starts("'''")) {
                    let s = if c == b'"' { TRIPLE } else { TRIPLE_SINGLE };
                    out.push((i, i + 3, Class::String));
                    (i, state) = (i + 3, s);
                    continue;
                }
                let mut e = i + 1;
                while e < b.len() && b[e] != c {
                    e += if b[e] == b'\\' { 2 } else { 1 };
                }
                if e >= b.len() && c == b'`' {
                    out.push((i, b.len(), Class::String));
                    return BACKTICK;
                }
                if e >= b.len() && c == b'\'' && self.way != Way::Code {
                    // An apostrophe
                    i += 1;
                    continue;
                }
                let e = (e + 1).min(b.len());
                let mut class = Class::String;
                if self.way == Way::Data {
                    let after = b[e..].iter().find(|c| !c.is_ascii_whitespace());
                    if after == Some(&b':') || after == Some(&b'=') {
                        class = Class::Name;
                    }
                }
                out.push((i, e, class));
                i = e;
                continue;
            }
            if c.is_ascii_digit() && !word_before {
                let n = rest.iter().take_while(|c| c.is_ascii_alphanumeric() || **c == b'.' || **c == b'_').count();
                out.push((i, i + n, Class::Number));
                i += n;
                continue;
            }
            if c.is_ascii_alphabetic() || c == b'_' || c >= 128 {
                let dash = matches!(self.way, Way::Data) || std::ptr::eq(self.words, CSS);
                let n = rest
                    .iter()
                    .take_while(|c| {
                        c.is_ascii_alphanumeric() || **c == b'_' || **c >= 128 || (dash && (**c == b'-' || **c == b'.'))
                    })
                    .count();
                if !WORDS {
                    i += n;
                    continue;
                }
                let w = &rest[..n];
                let known = self
                    .words
                    .split_ascii_whitespace()
                    .any(|k| if self.any_case { k.as_bytes().eq_ignore_ascii_case(w) } else { k.as_bytes() == w });
                if known {
                    out.push((i, i + n, Class::Keyword));
                } else if self.way == Way::Data {
                    let first = b[..i].iter().all(|c| c.is_ascii_whitespace() || *c == b'-');
                    let after = b[i + n..].iter().find(|c| !c.is_ascii_whitespace());
                    if first && matches!(after, Some(b':' | b'=')) {
                        out.push((i, i + n, Class::Name));
                    }
                } else if rest.get(n) == Some(&b'(') || (rest.get(n) == Some(&b'!') && rest.get(n + 1) == Some(&b'(')) {
                    out.push((i, i + n, Class::Name));
                }
                i += n;
                continue;
            }
            if self.way == Way::Data
                && c == b'['
                && b[..i].iter().all(|c| c.is_ascii_whitespace())
                && !std::ptr::eq(self.quotes, "\"")
            {
                // [section]
                if let Some(e) = memchr::memchr(b']', rest)
                    .filter(|e| b[i + e + 1..].iter().all(|c| c.is_ascii_whitespace() || *c == b']'))
                {
                    out.push((i, i + e + 1, Class::Keyword));
                    return NORMAL;
                }
            }
            i += 1;
        }
        if state == TAG { TAG } else { state }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parts(name: &str, text: &str) -> Vec<(String, Class)> {
        let l = language(name).unwrap();
        let mut state = 0;
        let mut all = vec![];
        for line in text.lines() {
            let mut out = vec![];
            state = l.read(line.as_bytes(), state, &mut out);
            all.extend(
                out.iter().map(|(a, b, c)| (String::from_utf8_lossy(&line.as_bytes()[*a..*b]).into_owned(), *c)),
            );
        }
        all
    }

    #[test]
    fn rust_code() {
        let p = parts("a.rs", "let x = \"a // b\"; // c\n/* one\ntwo */ fn go(1.5)");
        assert_eq!(
            p,
            [
                ("let".into(), Class::Keyword),
                ("\"a // b\"".into(), Class::String),
                ("// c".into(), Class::Comment),
                ("/* one".into(), Class::Comment),
                ("two */".into(), Class::Comment),
                ("fn".into(), Class::Keyword),
                ("go".into(), Class::Name),
                ("1.5".into(), Class::Number)
            ]
        );
    }

    #[test]
    fn data() {
        assert_eq!(parts("a.json", "{\"a\": \"b\", \"c\": 1}")[0], ("\"a\"".into(), Class::Name));
        assert_eq!(parts("a.json", "{\"a\": \"b\"}")[1], ("\"b\"".into(), Class::String));
        assert_eq!(parts("a.toml", "[one]\nname = 'x' # y").len(), 4);
        assert_eq!(parts("a.yaml", "site: http://a.b/c").len(), 1);
    }

    #[test]
    fn never_out_of_the_line() {
        for name in [
            "a.rs", "a.py", "a.js", "a.html", "a.json", "a.ini", "a.sql", "a.lua", "a.ps1", "a.md", "a.diff", "a.log",
            "a.css",
        ] {
            let l = language(name).unwrap();
            for text in [
                "", "\"", "'", "`", "\\", "\"\\", "/*", "<", "<a", "<a b='", "[", "é\"é", "\"\"\"", "--[[", "<!-",
                "1.", "#",
            ] {
                for state in 0..6 {
                    let mut out = vec![];
                    l.read(text.as_bytes(), state, &mut out);
                    assert!(out.iter().all(|(a, b, _)| a <= b && *b <= text.len()), "{name} {text} {state}");
                }
            }
        }
    }
}
