use super::{Expression, Node, Repeat, Set, word};

type Result<T> = std::result::Result<T, &'static str>;

const PAREN: &str = "Mismatched '(' and ')' in regular expression";
const BRACKET: &str = "Unexpected character within '[...]' in regular expression";
const CLASS: &str = "Invalid character class.";
const ESCAPE: &str = "The expression contained an invalid escaped character, or a trailing escape.";
const RANGE: &str =
    "The expression contained an invalid character range, such as [b-a] in most encodings.";
const REPEAT: &str = "One of *?+{ was not preceded by a valid regular expression.";
const UNCONSUMED: &str = "The parser did not consume the entire regular expression.";
const DEPTH: &str = "Expression nesting limit exceeded";

pub(super) fn compile(pattern: &str, insensitive: bool) -> Result<Expression> {
    let libcxx = crate::platform::ffi::libcxx_order();
    let mut parser = Parser {
        rest: pattern.as_bytes(),
        captures: 1,
        reference_base: 0,
        open: vec![],
        insensitive,
        libcxx,
    };
    let root = parser.alternatives(0)?;
    if !parser.rest.is_empty() {
        return Err(parser.error(PAREN, UNCONSUMED));
    }
    Ok(Expression {
        root,
        captures: parser.captures,
        insensitive,
        libcxx,
    })
}

struct Parser<'a> {
    rest: &'a [u8],
    captures: usize,
    reference_base: usize,
    open: Vec<usize>,
    insensitive: bool,
    libcxx: bool,
}

impl Parser<'_> {
    fn error(&self, gnu: &'static str, libcxx: &'static str) -> &'static str {
        if self.libcxx { libcxx } else { gnu }
    }

    fn next(&mut self) -> Option<u8> {
        let (&b, rest) = self.rest.split_first()?;
        self.rest = rest;
        Some(b)
    }

    fn take(&mut self, b: u8) -> bool {
        if self.rest.first() != Some(&b) {
            return false;
        }
        self.rest = &self.rest[1..];
        true
    }

    fn decimal(&mut self) -> Option<usize> {
        let length = self.rest.iter().take_while(|b| b.is_ascii_digit()).count();
        let digits = &self.rest[..length];
        self.rest = &self.rest[length..];
        std::str::from_utf8(digits).ok()?.parse().ok()
    }

    fn alternatives(&mut self, depth: usize) -> Result<Node> {
        if depth > 128 {
            return Err(DEPTH);
        }
        let mut choices = Vec::new();
        loop {
            let mut sequence = Vec::new();
            while !matches!(self.rest.first(), None | Some(b'|' | b')')) {
                let first = self.captures;
                let mut atom = self.atom(depth)?;
                let mut repeatable = !matches!(
                    atom,
                    Node::Begin | Node::End | Node::Boundary(_) | Node::Look(..)
                );
                let mut nesting = depth;
                while matches!(self.rest.first(), Some(b'?' | b'+' | b'*' | b'{')) {
                    if !repeatable {
                        return Err(self.error(PAREN, REPEAT));
                    }
                    nesting += 1;
                    if nesting > 128 {
                        return Err(DEPTH);
                    }
                    let (min, max) = self.bounds()?;
                    atom = Node::Repeat(Repeat {
                        body: Box::new(atom),
                        min,
                        max,
                        groups: first..self.captures,
                        greedy: !self.take(b'?'),
                    });
                    repeatable = !self.libcxx;
                }
                sequence.push(atom);
            }
            choices.push(if sequence.len() == 1 {
                sequence.pop().unwrap()
            } else {
                Node::Sequence(sequence)
            });
            if !self.take(b'|') {
                break;
            }
        }
        Ok(if choices.len() == 1 {
            choices.pop().unwrap()
        } else {
            Node::Choice(choices)
        })
    }

    fn bounds(&mut self) -> Result<(usize, usize)> {
        let range = self.error(
            "Invalid range in '{}' in regular expression",
            "The expression contained an invalid range in a {} expression.",
        );
        match self.next() {
            Some(b'?') => Ok((0, 1)),
            Some(b'*') => Ok((0, usize::MAX)),
            Some(b'+') => Ok((1, usize::MAX)),
            _ => {
                let min = self.decimal().ok_or(range)?;
                let max = if self.take(b',') {
                    if self.rest.starts_with(b"}") {
                        usize::MAX
                    } else {
                        self.decimal().ok_or(range)?
                    }
                } else {
                    min
                };
                if self.rest.is_empty() {
                    return Err(self.error(
                        "Mismatched '{' and '}' in regular expression",
                        "The expression contained mismatched { and }.",
                    ));
                }
                if !self.take(b'}') || max < min {
                    return Err(range);
                }
                Ok((min, max))
            }
        }
    }

    fn atom(&mut self, depth: usize) -> Result<Node> {
        Ok(match self.next().unwrap() {
            b'^' => Node::Begin,
            b'$' => Node::End,
            b'?' | b'+' | b'*' | b'{' => return Err(self.error(PAREN, REPEAT)),
            b']' | b'}' if self.libcxx => {
                return Err(if depth == 0 {
                    UNCONSUMED
                } else {
                    "The expression contained mismatched ( and )."
                });
            }
            b'(' => {
                let mut capture = None;
                let mut look = None;
                if self.take(b'?') {
                    match self.next() {
                        Some(b':') => (),
                        Some(b'=') => look = Some(true),
                        Some(b'!') => look = Some(false),
                        _ => {
                            return Err(self.error(
                                "Invalid '(?...)' zero-width assertion in regular expression",
                                REPEAT,
                            ));
                        }
                    }
                } else {
                    capture = Some(self.captures);
                    self.open.push(self.captures);
                    self.captures += 1;
                }
                // libc++ compiles the lookahead as a separate expression.
                // Its backreferences count from the first local capture.
                let base = self.reference_base;
                if self.libcxx && look.is_some() {
                    self.reference_base = self.captures - 1;
                }
                let body = self.alternatives(depth + 1)?;
                self.reference_base = base;
                if !self.take(b')') {
                    return Err(self.error(PAREN, "The expression contained mismatched ( and )."));
                }
                if let Some(id) = capture {
                    self.open.pop();
                    Node::Capture(id, Box::new(body))
                } else if let Some(positive) = look {
                    Node::Look(positive, Box::new(body))
                } else {
                    Node::Sequence(vec![body])
                }
            }
            b'[' => Node::Set(self.bracket()?),
            b'.' => {
                let mut set = Set::default();
                set.add(b'\n');
                set.add(b'\r');
                set.invert();
                Node::Set(set)
            }
            b'\\' if self.take(b'b') => Node::Boundary(true),
            b'\\' if self.take(b'B') => Node::Boundary(false),
            b'\\' if matches!(self.rest.first(), Some(b'1'..=b'9')) => {
                let id = self
                    .decimal()
                    .unwrap_or(usize::MAX)
                    .saturating_add(self.reference_base);
                if id >= self.captures {
                    return Err(self.error(
                        "Back-reference index exceeds current sub-expression count.",
                        "The expression contained an invalid back reference.",
                    ));
                }
                if !self.libcxx && self.open.contains(&id) {
                    return Err("Back-reference referred to an opened sub-expression.");
                }
                Node::Reference(id)
            }
            b => {
                let mut set = Set::default();
                let part = if b == b'\\' {
                    self.escape(true)?
                } else {
                    Part::Byte(b)
                };
                self.insert(&mut set, part);
                Node::Set(set)
            }
        })
    }

    fn escape(&mut self, outside: bool) -> Result<Part> {
        let Some(b) = self.next() else {
            return Err(self.error("Invalid escape at end of regular expression", ESCAPE));
        };
        Ok(Part::Byte(match b {
            b's' | b'S' | b'w' | b'W' | b'd' | b'D' => {
                let mut set = self.class(&[b.to_ascii_lowercase()])?;
                if b.is_ascii_uppercase() {
                    set.invert();
                }
                return Ok(Part::Class(set));
            }
            b't' => 9,
            b'n' => 10,
            b'v' => 11,
            b'f' => 12,
            b'r' => 13,
            b'b' => 8,
            b'0' => 0,
            b'B' | b'1'..=b'9' if !outside => return Err(self.error(BRACKET, ESCAPE)),
            b'c' => {
                let code = self.next().ok_or(self.error(
                    "invalid '\\cX' control character in regular expression",
                    ESCAPE,
                ))?;
                if self.libcxx {
                    if !code.is_ascii_alphabetic() {
                        return Err(ESCAPE);
                    }
                    code & 31
                } else {
                    code
                }
            }
            b'x' | b'u' => {
                let (count, error) = if b == b'x' {
                    (2, "Invalid '\\xNN' control character in regular expression")
                } else {
                    (
                        4,
                        "Invalid '\\uNNNN' control character in regular expression",
                    )
                };
                let mut value = 0u8;
                for _ in 0..count {
                    let digit = self
                        .next()
                        .and_then(|b| char::from(b).to_digit(16))
                        .ok_or(self.error(error, ESCAPE))?;
                    value = (value << 4) | digit as u8;
                }
                value
            }
            _ if self.libcxx && b.is_ascii_alphanumeric() => return Err(ESCAPE),
            _ => b,
        }))
    }

    fn insert(&self, set: &mut Set, part: Part) {
        match part {
            Part::Byte(b) => {
                set.add(b);
                if self.insensitive {
                    set.add(b.to_ascii_lowercase());
                    set.add(b.to_ascii_uppercase());
                }
            }
            Part::Class(other) => {
                for (word, bits) in set.0.iter_mut().zip(other.0) {
                    *word |= bits;
                }
            }
        }
    }

    fn class(&self, name: &[u8]) -> Result<Set> {
        let mut set = Set::default();
        for b in 0..=u8::MAX {
            let yes = match name {
                b"digit" | b"d" => b.is_ascii_digit(),
                b"space" | b"s" => b.is_ascii_whitespace() || b == 11,
                b"w" => word(b),
                b"alpha" => b.is_ascii_alphabetic(),
                b"alnum" => b.is_ascii_alphanumeric(),
                b"blank" => b == 9 || b == b' ',
                b"cntrl" => b.is_ascii_control(),
                b"graph" => b.is_ascii_graphic(),
                b"lower" => b.is_ascii_lowercase(),
                b"upper" => b.is_ascii_uppercase(),
                b"print" => b.is_ascii_graphic() || b == b' ',
                b"punct" => b.is_ascii_punctuation(),
                b"xdigit" => b.is_ascii_hexdigit(),
                _ => {
                    return Err(self.error(
                        CLASS,
                        "The expression contained an invalid character class name.",
                    ));
                }
            };
            if yes {
                self.insert(&mut set, Part::Byte(b));
            }
        }
        Ok(set)
    }

    fn part(&mut self) -> Result<Part> {
        let bracket = self.error(BRACKET, "The expression contained mismatched [ and ].");
        let b = self.next().ok_or(bracket)?;
        if b == b'\\' {
            return self.escape(false);
        }
        if b != b'[' || !matches!(self.rest.first(), Some(b':' | b'=' | b'.')) {
            return Ok(Part::Byte(b));
        }
        let kind = self.next().unwrap();
        let length = self
            .rest
            .windows(2)
            .position(|w| w == [kind, b']'])
            .ok_or(bracket)?;
        let name = &self.rest[..length];
        self.rest = &self.rest[length + 2..];
        if kind == b':' {
            return self.class(name).map(Part::Class);
        }
        let byte = collating_symbol(name).ok_or(self.error(
            "Invalid collate element.",
            "The expression contained an invalid collating element name.",
        ))?;
        if kind == b'=' && !self.libcxx {
            let mut set = Set::default();
            set.add(byte.to_ascii_uppercase());
            set.add(byte.to_ascii_lowercase());
            return Ok(Part::Class(set));
        }
        Ok(Part::Byte(byte))
    }

    fn bracket(&mut self) -> Result<Set> {
        let negative = self.take(b'^');
        let mut set = Set::default();
        while !self.take(b']') {
            let start = self.part()?;
            if !self.rest.starts_with(b"-") || self.rest.starts_with(b"-]") {
                self.insert(&mut set, start);
                continue;
            }
            self.next();
            let Part::Byte(first) = start else {
                return Err(self.error(
                    "Invalid start of '[x-x]' range in regular expression",
                    RANGE,
                ));
            };
            let Part::Byte(last) = self.part()? else {
                return Err(self.error("Invalid end of '[x-x]' range in regular expression", RANGE));
            };
            if self.libcxx {
                // libc++ compares translated unsigned endpoints.
                let fold = |b: u8| {
                    if self.insensitive {
                        b.to_ascii_lowercase()
                    } else {
                        b
                    }
                };
                let range = fold(first)..=fold(last);
                for b in 0..=255 {
                    if range.contains(&fold(b)) {
                        set.add(b);
                    }
                }
            } else {
                // libstdc++ compares char endpoints before case folding.
                let order = |b: u8| b ^ if std::ffi::c_char::MIN < 0 { 128 } else { 0 };
                if order(first) > order(last) {
                    return Err("Invalid range in bracket expression.");
                }
                for n in order(first)..=order(last) {
                    self.insert(&mut set, Part::Byte(order(n)));
                }
            }
        }
        if negative {
            set.invert();
        }
        Ok(set)
    }
}

enum Part {
    Byte(u8),
    Class(Set),
}

fn collating_symbol(name: &[u8]) -> Option<u8> {
    Some(match name {
        [b] => *b,
        b"NUL" => 0,
        b"alert" => 7,
        b"backspace" => 8,
        b"tab" => 9,
        b"newline" => 10,
        b"vertical-tab" => 11,
        b"form-feed" => 12,
        b"carriage-return" => 13,
        b"space" => b' ',
        b"exclamation-mark" => b'!',
        b"quotation-mark" => b'"',
        b"number-sign" => b'#',
        b"dollar-sign" => b'$',
        b"percent-sign" => b'%',
        b"ampersand" => b'&',
        b"apostrophe" => b'\'',
        b"left-parenthesis" => b'(',
        b"right-parenthesis" => b')',
        b"asterisk" => b'*',
        b"plus-sign" => b'+',
        b"comma" => b',',
        b"hyphen" | b"hyphen-minus" => b'-',
        b"period" | b"full-stop" => b'.',
        b"slash" | b"solidus" => b'/',
        b"colon" => b':',
        b"semicolon" => b';',
        b"less-than-sign" => b'<',
        b"equals-sign" => b'=',
        b"greater-than-sign" => b'>',
        b"question-mark" => b'?',
        b"commercial-at" => b'@',
        b"left-square-bracket" => b'[',
        b"backslash" | b"reverse-solidus" => b'\\',
        b"right-square-bracket" => b']',
        b"circumflex" => b'^',
        b"underscore" | b"low-line" => b'_',
        b"grave-accent" => b'\x60',
        b"left-curly-bracket" => b'{',
        b"vertical-line" => b'|',
        b"right-curly-bracket" => b'}',
        b"tilde" => b'~',
        _ => return None,
    })
}
