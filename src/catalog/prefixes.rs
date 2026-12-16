//! Move an initial article after the rest of a song title or artist name.
//! The original matcher operates on bytes with the current C++ locale.
use super::ffi::Alphabet;

pub struct Prefixes {
    alphabet: Alphabet,
    matcher: Matcher,
}

enum Matcher {
    Fixed(Vec<Term>),
    Variable(regex::bytes::Regex),
    Custom(String),
}

enum Term {
    Literal(Vec<u8>),
    Fixed(Vec<Atom>),
}

enum Atom {
    Byte(u8),
    Dot,
    Space { negated: bool },
    Set { bytes: Vec<u8>, negated: bool },
}

const META: &[u8] = br"\^$.|?*+()[]{}";

fn bracket(mut set: &[u8], alphabet: &Alphabet) -> Option<Vec<u8>> {
    if set.is_empty() {
        return None;
    }
    // libstdc++ and libc++ disagree on mixed ranges such as [A-z].
    // Expand only consecutive ASCII digits or letters of one case.
    if set.contains(&b'-')
        && (0..=u8::MAX).any(|b| alphabet.lower[usize::from(b)] != b.to_ascii_lowercase())
    {
        return None;
    }
    let mut bytes = Vec::with_capacity(set.len());
    while let Some((&start, tail)) = set.split_first() {
        if let [b'-', end, rest @ ..] = tail {
            if start > *end
                || !(start.is_ascii_digit() && end.is_ascii_digit()
                    || start.is_ascii_lowercase() && end.is_ascii_lowercase()
                    || start.is_ascii_uppercase() && end.is_ascii_uppercase())
            {
                return None;
            }
            bytes.extend(start.to_ascii_lowercase()..=end.to_ascii_lowercase());
            set = rest;
        } else if start.is_ascii_alphanumeric() {
            bytes.push(alphabet.lower[usize::from(start)]);
            set = tail;
        } else {
            return None;
        }
    }
    Some(bytes)
}

impl Atom {
    fn parse(rest: &mut &[u8], alphabet: &Alphabet) -> Option<Self> {
        let fold = |&b: &u8| alphabet.lower[usize::from(b)];
        let (byte, tail) = rest.split_first()?;
        *rest = tail;
        Some(match *byte {
            b'.' => Atom::Dot,
            b'\\' => {
                let (escaped, tail) = rest.split_first()?;
                *rest = tail;
                match escaped {
                    b's' | b'S' => Atom::Space {
                        negated: *escaped == b'S',
                    },
                    b if META.contains(b) => Atom::Byte(fold(b)),
                    _ => return None,
                }
            }
            b'[' => {
                let end = rest.iter().position(|&b| b == b']')?;
                let set = &rest[..end];
                let negated = set.starts_with(b"^");
                let set = &set[usize::from(negated)..];
                *rest = &rest[end + 1..];
                Atom::Set {
                    bytes: bracket(set, alphabet)?,
                    negated,
                }
            }
            _ if META.contains(byte) => return None,
            _ => Atom::Byte(fold(byte)),
        })
    }

    fn accepts(&self, c: u8, alphabet: &Alphabet) -> bool {
        let fold = |c: u8| alphabet.lower[usize::from(c)];
        match self {
            Atom::Byte(b) => fold(c) == *b,
            Atom::Dot => !matches!(c, b'\r' | b'\n'),
            Atom::Space { negated } => alphabet.space[usize::from(c)] != *negated,
            Atom::Set { bytes, negated } => bytes.contains(&fold(c)) != *negated,
        }
    }

    // Expand case and space classes with the same locale as fixed keys.
    // The Rust expression is strictly byte-oriented, including invalid UTF-8.
    fn append_class(&self, pattern: &mut String, alphabet: &Alphabet) {
        use std::fmt::Write;
        pattern.push('[');
        for byte in 0..=u8::MAX {
            if self.accepts(byte, alphabet) {
                write!(pattern, r"\x{byte:02x}").unwrap();
            }
        }
        pattern.push(']');
    }
}

impl Term {
    fn parse(term: &[u8], alphabet: &Alphabet) -> Option<Self> {
        let fold = |&b: &u8| alphabet.lower[usize::from(b)];
        if !term.iter().any(|b| META.contains(b)) {
            return Some(Self::Literal(term.iter().map(fold).collect()));
        }
        let mut atoms = Vec::new();
        let mut rest = term;
        while !rest.is_empty() {
            atoms.push(Atom::parse(&mut rest, alphabet)?);
        }
        Some(Self::Fixed(atoms))
    }

    fn len(&self) -> usize {
        match self {
            Self::Literal(bytes) => bytes.len(),
            Self::Fixed(atoms) => atoms.len(),
        }
    }

    fn matches(&self, prefix: &[u8], alphabet: &Alphabet) -> bool {
        let fold = |c: u8| alphabet.lower[usize::from(c)];
        match self {
            Self::Literal(bytes) => prefix.iter().zip(bytes).all(|(&c, &b)| fold(c) == b),
            Self::Fixed(atoms) => prefix
                .iter()
                .zip(atoms)
                .all(|(&c, atom)| atom.accepts(c, alphabet)),
        }
    }
}

fn quantifier(rest: &mut &[u8], pattern: &mut String) -> Option<()> {
    match *rest {
        [op @ (b'+' | b'*' | b'?'), tail @ ..] => {
            pattern.push(char::from(*op));
            *rest = tail;
        }
        [b'{', tail @ ..] => {
            let end = tail.iter().position(|&b| b == b'}')?;
            let counts = std::str::from_utf8(&tail[..end]).ok()?;
            let (min, max) = counts.split_once(',').unwrap_or((counts, ""));
            if min.is_empty() || !min.bytes().chain(max.bytes()).all(|b| b.is_ascii_digit()) {
                return None;
            }
            pattern.push('{');
            pattern.push_str(counts);
            pattern.push('}');
            *rest = &tail[end + 1..];
        }
        _ => return Some(()),
    }
    if let Some(tail) = rest.strip_prefix(b"?") {
        pattern.push('?');
        *rest = tail;
    }
    Some(())
}

// One anchored expression keeps the original alternative and greedy/lazy
// priority, including when a prefix itself can consume the separating space.
fn variable(terms: &[String], alphabet: &Alphabet) -> Option<regex::bytes::Regex> {
    let source = terms.join("|");
    let mut rest = source.as_bytes();
    let mut pattern = String::from(r"\A(");
    // The original regex wraps the whole match in an extra capture. Its
    // "$3,$2" therefore selects the first user capture (or the song title
    // if there isn't one), followed by the complete matched article.
    let mut captured = false;
    let mut groups = Vec::new();
    while !rest.is_empty() {
        if let Some(tail) = rest.strip_prefix(b"(") {
            groups.push(!captured);
            if let Some(tail) = tail.strip_prefix(b"?:") {
                pattern.push_str("(?:");
                rest = tail;
            } else {
                pattern.push_str(if captured { "(?:" } else { "(" });
                captured = true;
                rest = tail;
            }
        } else if let Some(tail) = rest.strip_prefix(b"|") {
            pattern.push('|');
            rest = tail;
        } else {
            if let Some(tail) = rest.strip_prefix(b")") {
                // Native libraries can disagree on whether a repeated
                // group keeps an earlier iteration's nested capture.
                if groups.pop()? && captured && matches!(tail.first(), Some(b'+' | b'*' | b'{')) {
                    return None;
                }
                pattern.push(')');
                rest = tail;
            } else {
                Atom::parse(&mut rest, alphabet)?.append_class(&mut pattern, alphabet);
            }
            quantifier(&mut rest, &mut pattern)?;
        }
        // Use the original expression if the expanded classes grow too large.
        if pattern.len() > 1 << 20 {
            return None;
        }
    }
    if !groups.is_empty() {
        return None;
    }
    pattern.push(')');
    Atom::Space { negated: false }.append_class(&mut pattern, alphabet);
    pattern.push_str(if captured {
        r"[^\r\n]+\z"
    } else {
        r"([^\r\n]+)\z"
    });
    regex::bytes::RegexBuilder::new(&pattern)
        .unicode(false)
        .build()
        .ok()
}

pub fn prefixes(terms: Vec<String>, alphabet: Alphabet) -> Box<Prefixes> {
    // The native builder compares by value with the first and last term
    // when adding delimiters. Repeated endpoints can change the expression.
    let repeated = terms.iter().enumerate().any(|(i, term)| {
        (i != 0 && term == &terms[0]) || (i + 1 != terms.len() && Some(term) == terms.last())
    });
    if !repeated {
        let fixed = terms
            .iter()
            .flat_map(|term| term.split('|'))
            .map(|term| Term::parse(term.as_bytes(), &alphabet))
            .collect::<Option<Vec<_>>>();
        if let Some(terms) = fixed {
            return Box::new(Prefixes {
                alphabet,
                matcher: Matcher::Fixed(terms),
            });
        }
        if let Some(pattern) = variable(&terms, &alphabet) {
            return Box::new(Prefixes {
                alphabet,
                matcher: Matcher::Variable(pattern),
            });
        }
    }
    let mut pattern = String::from("^((");
    for term in &terms {
        if Some(term) != terms.first() {
            pattern.push('|');
        }
        pattern.push_str(term);
        if Some(term) == terms.last() {
            pattern.push_str(r")\s(.+))$");
        }
    }

    Box::new(Prefixes {
        alphabet,
        matcher: Matcher::Custom(pattern),
    })
}

impl Prefixes {
    /// Nonempty for settings that need the full ordered matcher.
    pub fn pattern(&self) -> &str {
        match &self.matcher {
            Matcher::Custom(pattern) => pattern,
            _ => "",
        }
    }

    /// An empty result means the existing bytes can be retained as-is.
    pub fn reorder(&self, value: &[u8]) -> Vec<u8> {
        let (article, title) = match &self.matcher {
            Matcher::Custom(_) => return Vec::new(),
            Matcher::Variable(pattern) => {
                let Some(groups) = pattern.captures(value) else {
                    return Vec::new();
                };
                (
                    groups.get(1).unwrap().as_bytes(),
                    groups.get(2).map_or(&[][..], |m| m.as_bytes()),
                )
            }
            Matcher::Fixed(terms) => {
                let Some(n) = self.fixed_prefix(terms, value) else {
                    return Vec::new();
                };
                (&value[..n], &value[n + 1..])
            }
        };
        let mut out = Vec::with_capacity(article.len() + title.len() + 1);
        out.extend_from_slice(title);
        out.push(b',');
        out.extend_from_slice(article);
        out
    }

    fn fixed_prefix(&self, terms: &[Term], value: &[u8]) -> Option<usize> {
        for term in terms {
            let n = term.len();
            if value.len() < n + 2 || !self.alphabet.space[usize::from(value[n])] {
                continue;
            }
            let prefix = &value[..n];
            let rest = &value[n + 1..];
            if !term.matches(prefix, &self.alphabet)
                || rest.iter().any(|b| matches!(b, b'\r' | b'\n'))
            {
                continue;
            }
            return Some(n);
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn matcher(words: &[&str]) -> Box<Prefixes> {
        prefixes(
            words.iter().map(|v| String::from(*v)).collect(),
            Alphabet::classic(),
        )
    }

    #[test]
    fn articles_use_original_case_and_consume_one_space() {
        let p = matcher(&["The", "The Big", "A", "Él"]);
        assert!(p.pattern().is_empty());
        assert_eq!(p.reorder(b"THE Big Band"), b"Big Band,THE");
        assert_eq!(p.reorder(b"a  song"), b" song,a");
        assert_eq!(p.reorder(b"The\nTune"), b"Tune,The");
        assert_eq!(p.reorder("ÉL gato".as_bytes()), "gato,ÉL".as_bytes());
        for v in ["The", "The ", "The song\n", " The song", "él gato"] {
            assert!(p.reorder(v.as_bytes()).is_empty());
        }
    }

    #[test]
    fn fixed_width_patterns_match_bytes_in_alternative_order() {
        let p = matcher(&["T.e", "T[ah]e Big", "L[Aa]", "A[bc]"]);
        assert!(p.pattern().is_empty());
        assert_eq!(p.reorder(b"THE Big Band"), b"Big Band,THE");
        assert_eq!(p.reorder(b"T\0e\tSong"), b"Song,T\0e");
        assert_eq!(p.reorder(b"la  Song"), b" Song,la");
        assert_eq!(p.reorder(b"aC name"), b"name,aC");
        for v in [
            "T\ne name",
            "T\re name",
            "Ad name",
            "La ",
            "The song\n",
            "Tée Song",
        ] {
            assert!(p.reorder(v.as_bytes()).is_empty(), "{v}");
        }
    }

    #[test]
    fn article_alternatives_preserve_spacing_escapes_and_negated_sets() {
        let p = matcher(&[r"DJ\.|Dr\.", r"D[^J]", r"D\sJ", r"A\SB", "The"]);
        assert!(p.pattern().is_empty());
        for (input, expected) in [
            ("DJ. Title", "Title,DJ."),
            ("Dr.  Song", " Song,Dr."),
            ("Dx Band", "Band,Dx"),
            ("D\tJ Beat", "Beat,D\tJ"),
            ("A-B Album", "Album,A-B"),
        ] {
            assert_eq!(p.reorder(input.as_bytes()), expected.as_bytes());
        }
        for input in ["DJ Song", "Dj Song", "A B Album", "DrX Song"] {
            assert!(p.reorder(input.as_bytes()).is_empty());
        }
        assert_eq!(matcher(&[r"A\|B", "C+"]).reorder(b"a|b Band"), b"Band,a|b");
        assert!(!matcher(&[r"Dr\.|The", "[A-z]"]).pattern().is_empty());
    }

    #[test]
    fn variable_articles_preserve_greediness_and_alternative_order() {
        let p = matcher(&[
            r"Dr\.?|The",
            r"DJ\s+Mix",
            r"A\|B",
            "C+",
            "M.*?",
            "N.*",
            "R[ae]*",
        ]);
        assert!(p.pattern().is_empty());
        for (input, expected) in [
            ("DR Song", "Song,DR"),
            ("Dr.  Song", " Song,Dr."),
            ("dj\t Mix Band", "Band,dj\t Mix"),
            ("A|B Song", "Song,A|B"),
            ("ccc Title", "Title,ccc"),
            ("M One Two", "One Two,M"),
            ("N One Two", "Two,N One"),
            ("RaE Album", "Album,RaE"),
            ("the Big Band", "Big Band,the"),
        ] {
            assert_eq!(p.reorder(input.as_bytes()), expected.as_bytes());
        }
        for input in ["Dr.", "Dr. ", "Nr Song\n", "AA Song"] {
            assert!(p.reorder(input.as_bytes()).is_empty());
        }
        for native in [
            "(?:The|(A))+",
            "A++",
            "?abc",
            "[A-z]+",
            "a{,2}",
            "a{4,2}",
            "(?:x",
            "x)",
            r"\1",
            "xy**",
        ] {
            assert!(!matcher(&[native]).pattern().is_empty(), "{native}");
        }
    }

    #[test]
    fn counted_articles_and_non_capturing_groups_preserve_the_matched_spelling() {
        let p = matcher(&[
            r"(?:DJ|MC)\s{1,2}Mix",
            r"(?:La){2}",
            "S.{1,}?",
            "A(?:B(?:C|D))?",
        ]);
        assert!(p.pattern().is_empty());
        for (input, expected) in [
            ("dJ  Mix Title", "Title,dJ  Mix"),
            ("mc\tMix Artist", "Artist,mc\tMix"),
            ("LalA Song", "Song,LalA"),
            ("Some Big Band", "Big Band,Some"),
            ("Abd Band", "Band,Abd"),
            ("A Tune", "Tune,A"),
        ] {
            assert_eq!(p.reorder(input.as_bytes()), expected.as_bytes());
        }
        for input in ["DJ   Mix Title", "La Tune", "S Song", "Ab Band"] {
            assert!(p.reorder(input.as_bytes()).is_empty());
        }
    }

    #[cfg(feature = "native-tests")]
    #[test]
    fn captured_articles_keep_the_original_replacement_groups() {
        let terms = [r"The", r"D(J|jazz)", r"(MC)", "A+"];
        let rules = matcher(&terms);
        let mut host = crate::encoding::ffi::sort_locale().unwrap();
        host.pin_mut()
            .compile(&format!(r"^(({})\s(.+))$", terms.join("|")))
            .unwrap();
        for (input, expected) in [
            ("The Band", ",The"),
            ("Dj Band", "j,Dj"),
            ("DJAZZ Band", "JAZZ,DJAZZ"),
            ("mc Band", ",mc"),
        ] {
            assert_eq!(
                host.replace(input.as_bytes(), "$3,$2").unwrap(),
                expected.as_bytes()
            );
            assert_eq!(rules.reorder(input.as_bytes()), expected.as_bytes());
        }
        assert!(rules.pattern().is_empty());
        for terms in [
            &terms[..],
            &[r"(A+)", "The"],
            &[r"(?:(Th)e|An)?D", "MC"],
            &[r"D(.*?)(?:X|Y)", "The"],
            &[r"((?:Th|A).?)", "MC"],
        ] {
            let rules = matcher(terms);
            assert!(rules.pattern().is_empty());
            host.pin_mut()
                .compile(&format!(r"^(({})\s(.+))$", terms.join("|")))
                .unwrap();
            for stem in [
                "The", "D", "Dj", "DJAZZ", "MC", "TheD", "AnD", "AAA", "D Mix", "A",
            ] {
                for byte in 0..=u8::MAX {
                    let mut input = stem.as_bytes().to_vec();
                    input.push(byte);
                    if stem == "D Mix" {
                        input.extend_from_slice(b"X");
                    }
                    input.extend_from_slice(b" Song");
                    let expected = host.replace(&input, "$3,$2").unwrap();
                    let actual = rules.reorder(&input);
                    assert_eq!(if actual.is_empty() { &input } else { &actual }, &expected);
                }
            }
        }
    }

    #[cfg(feature = "native-tests")]
    #[test]
    fn variable_articles_match_the_host_for_every_byte() {
        let terms = [
            r"Dr\.?|The",
            r"DJ\s+Mix",
            r"A\|B",
            "C+",
            "M.*?",
            "N.*",
            "R[ae]*",
            r"B[^z]+\S",
            r"(?:X|Y).{1,2}?",
            r"(?:Z.){1}",
            r"V(?:[ab]|\s){1,}",
            "Q[A-Z]",
            "K[^a-h0-7]",
            "P[0-9A-Cm-o]+",
        ];
        let mut host = crate::encoding::ffi::sort_locale().unwrap();
        let alphabet = Alphabet::classic();
        let articles = prefixes(terms.iter().map(|s| s.to_string()).collect(), alphabet);
        assert!(articles.pattern().is_empty());
        host.pin_mut()
            .compile(&format!(r"^(({})\s(.+))$", terms.join("|")))
            .unwrap();
        let mut count = 0;
        for byte in 0..=u8::MAX {
            for prefix in [
                "Dr", "DJ", "A", "Cc", "M", "N", "Ra", "B", "X", "Y", "Z", "Va", "Q", "K", "P",
            ] {
                let mut value = prefix.as_bytes().to_vec();
                value.push(byte);
                value.extend_from_slice(match prefix {
                    "DJ" => b" Mix Tune",
                    "A" => b"B Title",
                    "B" => b"Q Track",
                    _ => b" Big Band",
                });
                let expected = host.replace(&value, "$3,$2").unwrap();
                let changed = articles.reorder(&value);
                let actual = if changed.is_empty() { &value } else { &changed };
                assert_eq!(actual, &expected, "{prefix}, byte={byte}");
                count += 1;
            }
        }
        assert_eq!(count, 3840);
    }

    #[test]
    fn article_ranges_require_a_consistent_alphabet() {
        let p = matcher(&["D[A-Z0-9]", "X[^a-c]"]);
        assert!(p.pattern().is_empty());
        assert_eq!(p.reorder(b"Dj Remix"), b"Remix,Dj");
        assert_eq!(p.reorder(b"D1 Song"), b"Song,D1");
        assert!(p.reorder(b"XB Song").is_empty());
        for native in ["[a-Z]", "[Z-a]", "[0-A]", "[b-a]", "[A--]"] {
            assert!(!matcher(&[native]).pattern().is_empty(), "{native}");
        }
        let mut alphabet = matcher(&[]).alphabet;
        alphabet.lower[usize::from(b'I')] = 0xfd;
        assert!(
            !prefixes(vec!["[A-Z]".into()], alphabet)
                .pattern()
                .is_empty()
        );
    }

    #[cfg(feature = "native-tests")]
    #[test]
    fn custom_article_replacements_match_platform_capture_order() {
        for term in [
            r"(?=The)T..",
            r"([a-z])\3",
            r"(?:(T)|(D))+",
            r"[[:alpha:]]+",
            r"[A-z]",
            r"(?:(D)|(a))+?",
            r"(?:a(b)?)+",
            r"(?!The).+",
        ] {
            let pattern = format!(r"^(({term})\s(.+))$");
            let mut host = crate::encoding::ffi::sort_locale().unwrap();
            host.pin_mut().compile(&pattern).unwrap();
            let rust = crate::expression::Expression::new(&pattern, true).unwrap();
            for byte in 0..=u8::MAX {
                for stem in ["", "T", "DT", "Th", "aba", "aD"] {
                    let text = [stem.as_bytes(), &[byte], b" Track"].concat();
                    assert_eq!(
                        rust.reorder(&text),
                        host.replace(&text, "$3,$2").unwrap(),
                        "{term} {text:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn custom_expressions_preserve_native_delimiters() {
        assert_eq!(
            matcher(&["[A-z]", "b.r"]).pattern(),
            r"^(([A-z]|b.r)\s(.+))$"
        );
        assert_eq!(
            matcher(&["A", "B", "A"]).pattern(),
            r"^((A)\s(.+))$|BA)\s(.+))$"
        );
    }

    #[test]
    fn no_ignored_words_preserves_the_original_sort_keys() {
        let p = matcher(&[]);
        assert!(p.pattern().is_empty());
        assert!(p.reorder(b"The Band").is_empty());
    }
}
