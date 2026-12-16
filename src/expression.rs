//! Byte expressions shared by custom device filters and article rules.
//! The regular subset uses regex::bytes. Backreferences and assertions
//! need ordered alternatives and captures from the path that matched.
mod parse;

use std::ops::Range;

pub(crate) struct Expression {
    root: Node,
    captures: usize,
    insensitive: bool,
    libcxx: bool,
}

enum Node {
    Set(Set),
    Begin,
    End,
    Boundary(bool),
    Reference(usize),
    Sequence(Vec<Node>),
    Choice(Vec<Node>),
    Capture(usize, Box<Node>),
    Look(bool, Box<Node>),
    Repeat(Repeat),
}

struct Repeat {
    body: Box<Node>,
    min: usize,
    max: usize,
    greedy: bool,
    groups: Range<usize>,
}

#[derive(Default)]
struct Set([u64; 4]);

impl Set {
    fn add(&mut self, b: u8) {
        self.0[usize::from(b / 64)] |= 1 << (b % 64);
    }

    fn contains(&self, b: u8) -> bool {
        self.0[usize::from(b / 64)] & (1 << (b % 64)) != 0
    }

    fn invert(&mut self) {
        self.0 = self.0.map(|word| !word);
    }
}

fn word(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_'
}

type Captures = Vec<Option<Range<usize>>>;

#[derive(Clone, Copy)]
enum Task<'a> {
    Visit(&'a Node),
    EndCapture(usize, usize),
    Repeat(&'a Repeat, usize, Option<usize>),
}

#[derive(Clone)]
struct State<'a> {
    at: usize,
    captures: Captures,
    tasks: Vec<Task<'a>>,
}

impl Expression {
    pub(crate) fn new(pattern: &str, insensitive: bool) -> Result<Self, String> {
        parse::compile(pattern, insensitive).map_err(String::from)
    }

    pub(crate) fn matches(&self, text: &[u8]) -> bool {
        (0..=text.len()).any(|at| {
            self.run(&self.root, text, at, vec![None; self.captures])
                .is_some()
        })
    }

    // Article expressions are anchored to the entire string. The original
    // replacement "$3,$2" may select a nested capture instead of the title.
    pub(crate) fn reorder(&self, text: &[u8]) -> Vec<u8> {
        let Some(groups) = self.run(&self.root, text, 0, vec![None; self.captures]) else {
            return text.to_vec();
        };
        let mut out = Vec::new();
        if let Some(Some(range)) = groups.get(3) {
            out.extend_from_slice(&text[range.clone()]);
        }
        out.push(b',');
        if let Some(Some(range)) = groups.get(2) {
            out.extend_from_slice(&text[range.clone()]);
        }
        out
    }

    // Repetitions and alternatives use an explicit stack. Only nested
    // assertions call run recursively, with depth bounded by the parser.
    fn run(&self, root: &Node, text: &[u8], at: usize, captures: Captures) -> Option<Captures> {
        let mut state = State {
            at,
            captures,
            tasks: vec![Task::Visit(root)],
        };
        let mut pending = Vec::new();
        loop {
            let at = state.at;
            let Some(task) = state.tasks.pop() else {
                return Some(state.captures);
            };
            let node = match task {
                Task::Visit(node) => node,
                Task::EndCapture(id, from) => {
                    state.captures[id] = Some(from..at);
                    continue;
                }
                Task::Repeat(repeat, n, previous) => {
                    if n >= repeat.max || (n >= repeat.min && previous == Some(at)) {
                        continue;
                    }
                    let may_stop = n >= repeat.min;
                    if may_stop {
                        pending.push(state.clone());
                    }
                    if self.libcxx {
                        state.captures[repeat.groups.clone()].fill(None);
                    }
                    state.tasks.push(Task::Repeat(repeat, n + 1, Some(at)));
                    state.tasks.push(Task::Visit(&repeat.body));
                    if may_stop && !repeat.greedy {
                        std::mem::swap(&mut state, pending.last_mut().unwrap());
                    }
                    continue;
                }
            };
            let matched = match node {
                Node::Set(bytes) => {
                    state.at += 1;
                    text.get(at).is_some_and(|&b| bytes.contains(b))
                }
                Node::Begin => at == 0,
                Node::End => at == text.len(),
                Node::Boundary(required) => {
                    let before = at > 0 && word(text[at - 1]);
                    let after = text.get(at).is_some_and(|&b| word(b));
                    (before != after) == *required
                }
                Node::Reference(id) => state.captures[*id].as_ref().is_some_and(|range| {
                    let original = &text[range.clone()];
                    state.at += original.len();
                    text.get(at..state.at).is_some_and(|s| {
                        if self.insensitive {
                            s.eq_ignore_ascii_case(original)
                        } else {
                            s == original
                        }
                    })
                }),
                Node::Capture(id, body) => {
                    state.tasks.push(Task::EndCapture(*id, at));
                    state.tasks.push(Task::Visit(body));
                    continue;
                }
                Node::Sequence(nodes) => {
                    state.tasks.extend(nodes.iter().rev().map(Task::Visit));
                    continue;
                }
                Node::Choice(choices) => {
                    for choice in choices[1..].iter().rev() {
                        let mut branch = state.clone();
                        branch.tasks.push(Task::Visit(choice));
                        pending.push(branch);
                    }
                    state.tasks.push(Task::Visit(&choices[0]));
                    continue;
                }
                Node::Look(positive, body) => {
                    match self.run(body, text, at, state.captures.clone()) {
                        Some(groups) if *positive => {
                            state.captures = groups;
                            true
                        }
                        result => result.is_some() == *positive,
                    }
                }
                Node::Repeat(repeat) => {
                    state.tasks.push(Task::Repeat(repeat, 0, None));
                    continue;
                }
            };
            if !matched {
                state = pending.pop()?;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn device_filters_preserve_lookahead_and_matched_bytes() {
        let filter = Expression::new(r"^Pad(?=1)|Z-([0-9])\1|(?!(?:bad))\xFF$", false).unwrap();
        for (name, found) in [
            (&b"Pad1"[..], true),
            (b"Pad2", false),
            (b"zPad1", false),
            (b"Z-11", true),
            (b"Z-10", false),
            (b"MIDI\xff", true),
            (b"", false),
        ] {
            assert_eq!(filter.matches(name), found, "{name:?}");
        }
        let filter = Expression::new(r"^(?=([A-Z]+))\1(?! MIDI)", false).unwrap();
        assert!(filter.matches(b"USB Audio"));
        assert!(!filter.matches(b"USB MIDI"));
    }

    #[test]
    fn articles_keep_capture_numbers_and_case() {
        for (term, text, expected) in [
            (r"[[:alpha:]]+", "THE Band", "Band,THE"),
            (r"([TD])\3", "Tt Band", "T,Tt"),
            (r"(?:Th(?=e)e|DJ)", "the Band", "Band,the"),
            (r"(?!Th)..", "The Band", "The Band"),
            (r"(DJ)?(X|Y)*", "dJyX Song", "dJ,dJyX"),
            (r"(?:D?)*", "DD Song", "Song,DD"),
        ] {
            let rule = Expression::new(&format!(r"^(({term})\s(.+))$"), true).unwrap();
            assert_eq!(rule.reorder(text.as_bytes()), expected.as_bytes(), "{term}");
        }
    }

    #[test]
    fn unmatched_capture_and_empty_repeat_do_not_advance_the_cursor() {
        assert!(!Expression::new(r"^(a)?b\1$", false).unwrap().matches(b"b"));
        assert!(Expression::new(r"^(?:a?)*b$", false).unwrap().matches(b"b"));
        assert!(
            Expression::new(r"^(?:ab){2,3}?c$", false)
                .unwrap()
                .matches(b"abababc")
        );
        assert!(
            !Expression::new(r"^(?:ab){2,3}?c$", false)
                .unwrap()
                .matches(b"abc")
        );
    }
}
