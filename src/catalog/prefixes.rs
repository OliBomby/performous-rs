//! Move an initial article after the rest of a song title or artist name.
//! The original matcher operates on bytes with the current C++ locale.
use super::ffi::Alphabet;

pub struct Prefixes {
    alphabet: Alphabet,
    terms: Vec<Term>,
    pattern: String,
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

impl Term {
    fn parse(term: &[u8], alphabet: &Alphabet) -> Option<Self> {
        let fold = |&b: &u8| alphabet.lower[usize::from(b)];
        const META: &[u8] = br"\^$.|?*+()[]{}";
        if !term.iter().any(|b| META.contains(b)) {
            return Some(Self::Literal(term.iter().map(fold).collect()));
        }
        // Keep ranges, captures and variable-length expressions
        // together in the native matcher. Splitting alternatives between
        // engines would change which prefix wins.
        let mut atoms = Vec::new();
        let mut rest = term;
        while let Some((byte, tail)) = rest.split_first() {
            rest = tail;
            atoms.push(match *byte {
                b'.' => Atom::Dot,
                b'\\' => {
                    let (escaped, tail) = rest.split_first()?;
                    rest = tail;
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
                    if set.is_empty() || !set.iter().all(u8::is_ascii_alphanumeric) {
                        return None;
                    }
                    rest = &rest[end + 1..];
                    Atom::Set {
                        bytes: set.iter().map(fold).collect(),
                        negated,
                    }
                }
                _ if META.contains(byte) => return None,
                _ => Atom::Byte(fold(byte)),
            });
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
            Self::Fixed(atoms) => prefix.iter().zip(atoms).all(|(&c, atom)| match atom {
                Atom::Byte(b) => fold(c) == *b,
                Atom::Dot => !matches!(c, b'\r' | b'\n'),
                Atom::Space { negated } => alphabet.space[usize::from(c)] != *negated,
                Atom::Set { bytes, negated } => bytes.contains(&fold(c)) != *negated,
            }),
        }
    }
}

pub fn prefixes(terms: Vec<String>, alphabet: Alphabet) -> Box<Prefixes> {
    // The native builder compares by value with the first and last term
    // when adding delimiters. Repeated endpoints can change the expression.
    let repeated = terms.iter().enumerate().any(|(i, term)| {
        (i != 0 && term == &terms[0]) || (i + 1 != terms.len() && Some(term) == terms.last())
    });
    let parsed = if repeated {
        None
    } else {
        // A pipe inside a class or following an escape leaves an incomplete
        // atom. In that case the entire original expression stays native.
        terms
            .iter()
            .flat_map(|term| term.split('|'))
            .map(|term| Term::parse(term.as_bytes(), &alphabet))
            .collect::<Option<Vec<_>>>()
    };
    let mut pattern = String::new();
    if parsed.is_none() {
        pattern.push_str("^((");
        for term in &terms {
            if Some(term) != terms.first() {
                pattern.push('|');
            }
            pattern.push_str(term);
            if Some(term) == terms.last() {
                pattern.push_str(r")\s(.+))$");
            }
        }
    }
    Box::new(Prefixes {
        alphabet,
        terms: parsed.unwrap_or_default(),
        pattern,
    })
}

impl Prefixes {
    /// Nonempty only for settings that require the platform regex engine.
    pub fn pattern(&self) -> &str {
        &self.pattern
    }

    /// An empty result means the existing bytes can be retained as-is.
    pub fn reorder(&self, value: &[u8]) -> Vec<u8> {
        for term in &self.terms {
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
            let mut out = Vec::with_capacity(value.len());
            out.extend_from_slice(rest);
            out.push(b',');
            out.extend_from_slice(prefix);
            return out;
        }
        Vec::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn matcher(words: &[&str]) -> Box<Prefixes> {
        prefixes(
            words.iter().map(|v| String::from(*v)).collect(),
            Alphabet {
                lower: std::array::from_fn(|i| (i as u8).to_ascii_lowercase()),
                space: std::array::from_fn(|i| (i as u8).is_ascii_whitespace() || i == 11),
            },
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
        assert!(!matcher(&[r"A\|B", "C+"]).pattern().is_empty());
        assert!(!matcher(&[r"Dr\.|The", "[A-Z]"]).pattern().is_empty());
    }

    #[test]
    fn custom_expressions_preserve_native_delimiters() {
        assert_eq!(
            matcher(&["[A-Z]", "b.r"]).pattern(),
            r"^(([A-Z]|b.r)\s(.+))$"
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
