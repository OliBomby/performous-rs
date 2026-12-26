//! Move an initial article after the rest of a song title or artist name.
//! Matching is byte-oriented with ASCII case folding.
use super::types::Alphabet;

pub struct Prefixes {
    alphabet: Alphabet,
    matcher: Matcher,
}

enum Matcher {
    Literal(Vec<Vec<u8>>),
    Fixed(Vec<Vec<ByteSet>>),
    Variable(regex::bytes::Regex),
}

// Captures cost more than the entire sort-key operation on short titles.
// Read fixed-width alternatives from the regex parser, so the common path
// needs only one table lookup per byte and no capture allocation.
type ByteSet = [bool; 256];

fn fixed_term(term: &regex_syntax::hir::Hir) -> Option<Vec<ByteSet>> {
    use regex_syntax::hir::{Class, HirKind};
    let parts = match term.kind() {
        HirKind::Concat(parts) => parts.as_slice(),
        _ => std::slice::from_ref(term),
    };
    let mut sets = Vec::new();
    for part in parts {
        match part.kind() {
            HirKind::Empty => (),
            HirKind::Literal(literal) => {
                for &byte in &literal.0 {
                    let mut set = [false; 256];
                    set[byte as usize] = true;
                    sets.push(set);
                }
            }
            HirKind::Class(Class::Bytes(class)) => {
                let mut set = [false; 256];
                for range in class.ranges() {
                    set[range.start() as usize..=range.end() as usize].fill(true);
                }
                sets.push(set);
            }
            _ => return None,
        }
    }
    Some(sets)
}

fn fixed_terms(hir: &regex_syntax::hir::Hir) -> Option<Vec<Vec<ByteSet>>> {
    match hir.kind() {
        regex_syntax::hir::HirKind::Alternation(terms) => terms.iter().map(fixed_term).collect(),
        _ => Some(vec![fixed_term(hir)?]),
    }
}

pub(crate) fn prefixes(terms: Vec<String>, alphabet: Alphabet) -> Result<Box<Prefixes>, regex::Error> {
    if terms.iter().all(|word| !word.contains(regex_syntax::is_meta_character)) {
        let literals = terms
            .into_iter()
            .map(|mut term| {
                term.make_ascii_lowercase();
                term.into_bytes()
            })
            .collect();
        return Ok(Box::new(Prefixes {
            alphabet,
            matcher: Matcher::Literal(literals),
        }));
    }
    let pattern = terms.join("|");
    // Parse the terms independently of our wrapper so a stray parenthesis
    // cannot change the mandatory capture group.
    let hir = regex_syntax::ParserBuilder::new()
        .utf8(false)
        .unicode(false)
        .case_insensitive(true)
        .crlf(true)
        .build()
        .parse(&pattern)
        .map_err(|error| regex::Error::Syntax(error.to_string()))?;
    // Bound the expansion of a user-supplied rule into byte sets.
    let matcher = if pattern.len() <= 1024
        && let Some(terms) = fixed_terms(&hir)
    {
        Matcher::Fixed(terms)
    } else {
        // Preserve the original capture numbering. A capturing group inside
        // a configured term takes the slot normally used for the title.
        let pattern = format!(r"\A({})[\x09-\x0d ](.+)\z", pattern);
        Matcher::Variable(
            regex::bytes::RegexBuilder::new(&pattern)
                .unicode(false)
                .case_insensitive(true)
                .crlf(true)
                .build()?,
        )
    };
    Ok(Box::new(Prefixes { alphabet, matcher }))
}

impl Prefixes {
    /// An empty result means the existing bytes can be retained as-is.
    pub(crate) fn reorder(&self, value: &[u8]) -> Vec<u8> {
        let (article, title) = match &self.matcher {
            Matcher::Variable(pattern) => {
                let Some(groups) = pattern.captures(value) else {
                    return Vec::new();
                };
                (
                    groups.get(1).unwrap().as_bytes(),
                    groups.get(2).map_or(&[][..], |m| m.as_bytes()),
                )
            }
            Matcher::Literal(terms) => {
                let Some(n) = self.fixed_prefix(terms, value, |term, prefix| {
                    term.iter()
                        .zip(prefix)
                        .all(|(&b, &c)| self.alphabet.lower[c as usize] == b)
                }) else {
                    return Vec::new();
                };
                (&value[..n], &value[n + 1..])
            }
            Matcher::Fixed(terms) => {
                let Some(n) = self.fixed_prefix(terms, value, |term, prefix| {
                    prefix.iter().zip(term).all(|(&c, accepted)| accepted[c as usize])
                }) else {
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

    fn fixed_prefix<T>(&self, terms: &[Vec<T>], value: &[u8], matches: impl Fn(&[T], &[u8]) -> bool) -> Option<usize> {
        for term in terms {
            let n = term.len();
            if value.len() < n + 2 || !self.alphabet.space[usize::from(value[n])] {
                continue;
            }
            let prefix = &value[..n];
            let rest = &value[n + 1..];
            if !matches(term, prefix) || memchr::memchr2(b'\r', b'\n', rest).is_some() {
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
        prefixes(words.iter().map(|v| String::from(*v)).collect(), Alphabet::classic()).unwrap()
    }

    #[test]
    fn articles_use_original_case_and_consume_one_space() {
        let p = matcher(&["The", "The Big", "A", "Él"]);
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
        assert_eq!(p.reorder(b"THE Big Band"), b"Big Band,THE");
        assert_eq!(p.reorder(b"T\0e\tSong"), b"Song,T\0e");
        assert_eq!(p.reorder(b"la  Song"), b" Song,la");
        assert_eq!(p.reorder(b"aC name"), b"name,aC");
        for v in ["T\ne name", "T\re name", "Ad name", "La ", "The song\n", "Tée Song"] {
            assert!(p.reorder(v.as_bytes()).is_empty(), "{v}");
        }
    }

    #[test]
    fn article_alternatives_preserve_spacing_escapes_and_negated_sets() {
        let p = matcher(&[r"DJ\.|Dr\.", r"D[^J]", r"D\sJ", r"A\SB", "The"]);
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
    }

    #[test]
    fn variable_articles_preserve_greediness_and_alternative_order() {
        let p = matcher(&[r"Dr\.?|The", r"DJ\s+Mix", r"A\|B", "C+", "M.*?", "N.*", "R[ae]*"]);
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
    }

    #[test]
    fn invalid_article_patterns_are_reported() {
        for pattern in [
            r"(?=The)",
            r"(?!Th)..",
            r"([TD])\1",
            "x)|(y",
            "(?:x",
            "x)",
            "[b-a]",
            "a{4,2}",
        ] {
            assert!(
                prefixes(vec![pattern.to_owned()], Alphabet::classic()).is_err(),
                "{pattern}"
            );
        }
    }

    #[test]
    fn counted_articles_and_non_capturing_groups_preserve_the_matched_spelling() {
        let p = matcher(&[r"(?:DJ|MC)\s{1,2}Mix", r"(?:La){2}", "S.{1,}?", "A(?:B(?:C|D))?"]);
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

    #[test]
    fn article_ranges_require_a_consistent_alphabet() {
        let p = matcher(&["D[A-Z0-9]", "X[^a-c]"]);
        assert_eq!(p.reorder(b"Dj Remix"), b"Remix,Dj");
        assert_eq!(p.reorder(b"D1 Song"), b"Song,D1");
        assert!(p.reorder(b"XB Song").is_empty());
    }

    #[test]
    fn duplicates_and_captured_articles_preserve_order() {
        assert_eq!(matcher(&["A", "B", "A"]).reorder(b"A song"), b"song,A");
        assert_eq!(matcher(&["(DJ)?(X|Y)*"]).reorder(b"dJyX Song"), b"dJ,dJyX");
    }

    #[test]
    fn no_ignored_words_preserves_the_original_sort_keys() {
        let p = matcher(&[]);
        assert!(p.reorder(b"The Band").is_empty());
    }
}
