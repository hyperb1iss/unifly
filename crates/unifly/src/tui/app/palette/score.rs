//! How a typed query ranks the palette's entries.
//!
//! A query is split into words, and every word has to match somewhere in
//! an entry. Words match names as they are written first, and only then as
//! scattered letters in order (`fwz` finds `Firewall Zones`). Addresses are
//! only ever matched as written: digits scattered over an IP mean nothing.
//!
//! The index folds its text once, so scoring a keypress is comparisons
//! alone and allocates nothing.

use std::net::IpAddr;
use std::ops::Range;

const EXACT: i32 = 1000;
const PREFIX: i32 = 800;
const WORD: i32 = 650;
const INSIDE: i32 = 450;
/// Scattered letters never outrank a word matched as written.
const SCATTERED: Range<i32> = 1..400;
/// The most another word for an entry counts, however well it matches:
/// the line does not show it, so what it does show comes first.
const ALIAS: i32 = 300;

/// Shortest bare run of hex digits read as part of a MAC, so that names
/// such as `cafe` or `ad` do not drag in every address holding them.
const MAC_DIGITS: usize = 4;

/// What a field holds, which decides how it is matched.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Shape {
    /// A name: as written, or as scattered letters.
    Name,
    /// Matched as written only.
    Plain,
    /// An IP address: as written, or by value for a whole one.
    Address(IpAddr),
    /// A MAC, matched on its digits whatever separates them.
    Mac,
}

/// One searchable text of an entry, folded once for matching.
#[derive(Debug, Clone)]
pub(super) struct Field {
    shown: String,
    shape: Shape,
    /// Lowercase characters, one for each shown: match positions are the
    /// shown text's own.
    folded: Vec<char>,
    /// Whether a word starts at each character.
    starts: Vec<bool>,
}

impl Field {
    fn new(shown: String, shape: Shape) -> Self {
        let mut folded = Vec::with_capacity(shown.len());
        let mut starts = Vec::with_capacity(shown.len());
        let mut before: Option<char> = None;
        for ch in shown.chars() {
            starts.push(before.is_none_or(|before| {
                !before.is_alphanumeric() || (before.is_lowercase() && ch.is_uppercase())
            }));
            folded.push(fold(ch));
            before = Some(ch);
        }
        Self {
            shown,
            shape,
            folded,
            starts,
        }
    }

    pub(super) fn name(shown: impl Into<String>) -> Self {
        Self::new(shown.into(), Shape::Name)
    }

    pub(super) fn plain(shown: impl Into<String>) -> Self {
        Self::new(shown.into(), Shape::Plain)
    }

    pub(super) fn address(ip: IpAddr) -> Self {
        Self::new(ip.to_string(), Shape::Address(ip))
    }

    pub(super) fn mac(mac: impl Into<String>) -> Self {
        Self::new(mac.into(), Shape::Mac)
    }

    pub(super) fn shown(&self) -> &str {
        &self.shown
    }

    /// How well `word` matches, with the positions it matched added to
    /// `marks` when the caller draws them.
    fn score(&self, word: &Word, marks: Option<&mut Vec<usize>>) -> Option<i32> {
        if let Shape::Mac = self.shape {
            return self.score_mac(word, marks);
        }
        if let (Shape::Address(ip), Some(wanted)) = (self.shape, word.address)
            && ip == wanted
        {
            if let Some(marks) = marks {
                marks.extend(0..self.folded.len());
            }
            return Some(EXACT);
        }
        if let Some(at) = self.find(&word.chars) {
            if let Some(marks) = marks {
                marks.extend(at..at + word.chars.len());
            }
            return Some(self.as_written(at, word.chars.len()));
        }
        (self.shape == Shape::Name)
            .then(|| self.scattered(&word.chars, marks))
            .flatten()
    }

    fn as_written(&self, at: usize, len: usize) -> i32 {
        let class = if len == self.folded.len() {
            EXACT
        } else if at == 0 {
            PREFIX
        } else if self.starts[at] {
            WORD
        } else {
            INSIDE
        };
        class - slack(self.folded.len(), len)
    }

    /// Where `needle` stands as written: at the start of a word when it
    /// does so anywhere, else at its first place.
    fn find(&self, needle: &[char]) -> Option<usize> {
        let mut inside = None;
        for (at, window) in self.folded.windows(needle.len()).enumerate() {
            if window == needle {
                if self.starts[at] {
                    return Some(at);
                }
                inside = inside.or(Some(at));
            }
        }
        inside
    }

    /// The best way to read `needle` as letters scattered in order,
    /// starting at a word.
    fn scattered(&self, needle: &[char], marks: Option<&mut Vec<usize>>) -> Option<i32> {
        let first = *needle.first()?;
        let mut best: Option<(i32, usize)> = None;
        for from in (0..self.folded.len()).filter(|at| self.starts[*at]) {
            if self.folded[from] != first {
                continue;
            }
            let Some(score) = self.walk(from, needle, |_| {}) else {
                // Nothing further along holds what this start is missing.
                break;
            };
            if best.is_none_or(|(top, _)| score > top) {
                best = Some((score, from));
            }
        }
        let (score, from) = best?;
        if let Some(marks) = marks {
            self.walk(from, needle, |at| marks.push(at));
        }
        Some(score)
    }

    /// Follow `needle` through the text from `from`, taking each letter at
    /// the next word start that has it before a loose one inside a word.
    fn walk(&self, from: usize, needle: &[char], mut each: impl FnMut(usize)) -> Option<i32> {
        let mut score = 100;
        let mut last: Option<usize> = None;
        for (index, letter) in needle.iter().enumerate() {
            let at = match last {
                None => from,
                Some(last) => {
                    let next = last + 1;
                    let hit = |at: &usize| self.folded[*at] == *letter;
                    let nearest = (next..self.folded.len()).find(hit)?;
                    if nearest == next {
                        nearest
                    } else {
                        // A word start further on may only be taken when
                        // the letters after it still fit behind it.
                        (nearest..self.folded.len())
                            .filter(hit)
                            .find(|at| {
                                self.starts[*at] && self.holds(*at + 1, &needle[index + 1..])
                            })
                            .unwrap_or(nearest)
                    }
                }
            };
            if self.starts[at] {
                score += 30;
            }
            match last {
                Some(last) if at == last + 1 => score += 15,
                Some(last) => score -= to_i32(at - last).min(12),
                None => {}
            }
            each(at);
            last = Some(at);
        }
        score -= slack(self.folded.len(), needle.len()) / 4;
        Some(score.clamp(SCATTERED.start, SCATTERED.end))
    }

    /// Whether `needle` still reads, in order, from `from` on.
    fn holds(&self, from: usize, needle: &[char]) -> bool {
        let mut rest = self.folded[from.min(self.folded.len())..].iter();
        needle.iter().all(|letter| rest.any(|ch| ch == letter))
    }

    fn score_mac(&self, word: &Word, marks: Option<&mut Vec<usize>>) -> Option<i32> {
        let wanted = word.mac.as_ref()?;
        let digits = || {
            self.folded
                .iter()
                .enumerate()
                .filter(|(_, ch)| ch.is_ascii_hexdigit())
        };
        let len = digits().count();
        let last = len.checked_sub(wanted.digits.len())?;
        let step = if wanted.octets { 2 } else { 1 };
        let at = (0..=last).step_by(step).find(|at| {
            digits()
                .skip(*at)
                .zip(&wanted.digits)
                .all(|((_, held), wanted)| held == wanted)
        })?;
        if let Some(marks) = marks {
            let mut hit = digits()
                .skip(at)
                .take(wanted.digits.len())
                .map(|(at, _)| at);
            if let Some(first) = hit.next() {
                marks.extend(first..=hit.last().unwrap_or(first));
            }
        }
        let class = if wanted.digits.len() == len {
            EXACT
        } else if at == 0 {
            PREFIX
        } else {
            INSIDE
        };
        Some(class - slack(len, wanted.digits.len()))
    }
}

fn fold(ch: char) -> char {
    ch.to_lowercase().next().unwrap_or(ch)
}

fn to_i32(count: usize) -> i32 {
    i32::try_from(count).unwrap_or(i32::MAX)
}

/// What a match loses for the text it leaves over, so that of two names
/// matched the same way the shorter one leads.
fn slack(len: usize, matched: usize) -> i32 {
    to_i32(len.saturating_sub(matched)).min(60)
}

/// The hex digits of a word that may be part of a MAC.
#[derive(Debug, Clone)]
struct MacDigits {
    digits: Vec<char>,
    /// Whether the word separates its octets, which then have to line up.
    octets: bool,
}

impl MacDigits {
    fn parse(word: &str) -> Option<Self> {
        let octets = word.contains([':', '-']);
        // `aabb.ccdd.eeff` is a MAC; any other dotted word is an address
        // or a name.
        let dotted = word.contains('.');
        if dotted && !(word.split('.').count() == 3 && word.split('.').all(|part| part.len() == 4))
        {
            return None;
        }
        let digits: Vec<char> = word
            .chars()
            .filter(|ch| !matches!(ch, ':' | '-' | '.'))
            .collect();
        let enough = if octets { 2 } else { MAC_DIGITS };
        (digits.len() >= enough && digits.iter().all(char::is_ascii_hexdigit))
            .then_some(Self { digits, octets })
    }
}

/// One word of a query.
#[derive(Debug, Clone)]
struct Word {
    chars: Vec<char>,
    /// The address the word writes out in full, in any spelling.
    address: Option<IpAddr>,
    mac: Option<MacDigits>,
}

/// A query, read once for each keypress.
#[derive(Debug, Clone, Default)]
pub(super) struct Query {
    words: Vec<Word>,
}

impl Query {
    pub(super) fn parse(text: &str) -> Self {
        let words = text
            .split_whitespace()
            .map(|word| {
                let chars: Vec<char> = word.chars().map(fold).collect();
                let folded: String = chars.iter().collect();
                Word {
                    address: folded.parse().ok(),
                    mac: MacDigits::parse(&folded),
                    chars,
                }
            })
            .collect();
        Self { words }
    }

    pub(super) fn is_empty(&self) -> bool {
        self.words.is_empty()
    }

    /// How well the query matches an entry: the sum of each word's best
    /// field, or `None` when a word matches nowhere. `tag` is the entry's
    /// kind, which a word may name to narrow the list (`client lamp`).
    pub(super) fn score(
        &self,
        tag: &str,
        label: &Field,
        facts: &[Field],
        aliases: Option<&Field>,
    ) -> Option<i32> {
        let mut total = 0;
        for word in &self.words {
            let named = label.score(word, None).map(|score| score + 40);
            let fact = facts.iter().filter_map(|fact| fact.score(word, None)).max();
            total += named
                .max(fact)
                .or_else(|| alias(aliases, word))
                .or_else(|| names_kind(tag, word))?;
        }
        Some(total)
    }

    /// The characters of `field` the query matched, in order.
    pub(super) fn marks(&self, field: &Field) -> Vec<usize> {
        let mut marks = Vec::new();
        for word in &self.words {
            field.score(word, Some(&mut marks));
        }
        marks.sort_unstable();
        marks.dedup();
        marks
    }
}

/// Shortest word that may name something its line does not show.
const HIDDEN_WORD: usize = 3;

fn alias(aliases: Option<&Field>, word: &Word) -> Option<i32> {
    let aliases = aliases.filter(|_| word.chars.len() >= HIDDEN_WORD)?;
    let at = aliases.find(&word.chars)?;
    aliases.starts[at].then_some(ALIAS)
}

/// A word that names the entry's kind matches it, below anything it
/// matches by name.
fn names_kind(tag: &str, word: &Word) -> Option<i32> {
    let mut rest = tag.chars().map(fold);
    (word.chars.len() >= HIDDEN_WORD && word.chars.iter().all(|ch| rest.next() == Some(*ch)))
        .then_some(40)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn score(query: &str, field: &Field) -> Option<i32> {
        Query::parse(query).score("thing", field, &[], None)
    }

    fn marked(query: &str, field: &Field) -> String {
        let marks = Query::parse(query).marks(field);
        field
            .shown()
            .chars()
            .enumerate()
            .map(|(at, ch)| if marks.contains(&at) { ch } else { '_' })
            .collect()
    }

    /// `names` ranked for `query`, best first, without the ones it misses.
    fn ranked<'a>(query: &str, names: &[&'a str]) -> Vec<&'a str> {
        let mut hits: Vec<(i32, &str)> = names
            .iter()
            .filter_map(|name| Some((score(query, &Field::name(*name))?, *name)))
            .collect();
        hits.sort_by_key(|(score, _)| std::cmp::Reverse(*score));
        hits.into_iter().map(|(_, name)| name).collect()
    }

    #[test]
    fn closer_readings_of_a_name_rank_first() {
        assert_eq!(
            ranked(
                "core",
                &[
                    "scoreboard",
                    "sw-core",
                    "core-closet",
                    "core",
                    "c-o-r-e",
                    "attic"
                ]
            ),
            ["core", "core-closet", "sw-core", "scoreboard", "c-o-r-e"]
        );
        // Of two names matched the same way, the shorter leads.
        assert_eq!(ranked("ap-", &["ap-gallery", "ap-dock"])[0], "ap-dock");
    }

    #[test]
    fn scattered_letters_match_in_order_from_a_word_start() {
        let zones = Field::name("Firewall Zones");
        assert!(score("fwz", &zones).is_some());
        assert_eq!(marked("fz", &zones), "F________Z____");
        assert_eq!(score("zf", &zones), None, "order matters");
        assert_eq!(score("wz", &zones), None, "a word has to start it");
        // A start that leads nowhere does not hide a later one that works.
        assert_eq!(
            marked("wfo", &Field::name("WiFi Overview")),
            "W_F__O_______"
        );
        // Taking a later word start must not lose the letters after it.
        assert!(score("abc", &Field::name("a xb c b")).is_some());
    }

    #[test]
    fn every_word_has_to_match_and_may_name_the_kind() {
        let lamp = Field::name("Studio Lamp");
        let facts = [Field::address("10.40.20.7".parse().expect("ip"))];
        let hit = |query: &str| Query::parse(query).score("client", &lamp, &facts, None);
        assert!(hit("lamp 20.7").is_some());
        assert!(hit("client lamp").is_some());
        assert_eq!(hit("lamp kitchen"), None);
        assert_eq!(hit("network lamp"), None);
        assert!(hit("lamp") > hit("client"), "a name outranks a kind");
    }

    #[test]
    fn an_address_matches_as_written_and_by_value() {
        let v4 = Field::address("10.40.0.1".parse().expect("ip"));
        let longer = Field::address("10.40.0.15".parse().expect("ip"));
        assert!(score("10.40.0.1", &v4) > score("10.40.0.1", &longer));
        assert_eq!(score("1041", &longer), None, "digits never scatter");
        assert_eq!(marked("0.15", &longer), "______0.15");

        let v6 = Field::address("2001:db8::1".parse().expect("ip"));
        assert!(score("2001:0DB8:0:0:0:0:0:1", &v6).is_some());
        assert_eq!(score("2001:db8::2", &v6), None);
    }

    #[test]
    fn a_mac_matches_whatever_separates_its_digits() {
        let mac = Field::mac("02:42:ac:11:00:0f");
        for written in [
            "02:42:ac:11:00:0f",
            "02-42-AC-11-00-0F",
            "0242.ac11.000f",
            "0242ac11000f",
        ] {
            let hit = score(written, &mac).expect(written);
            assert!(hit >= EXACT, "{written}: {hit}");
            assert_eq!(marked(written, &mac), mac.shown(), "{written}");
        }
        assert_eq!(marked("ac:11", &mac), "______ac:11______");
        assert_eq!(marked("c110", &mac), "_______c:11:0____");
        // Separated octets line up with octets, and a short bare word is a
        // word, not digits.
        assert_eq!(score("2:ac", &mac), None);
        assert_eq!(score("42a", &mac), None);
        assert_eq!(score("10.42", &Field::mac("10:42:00:00:00:00")), None);
    }

    #[test]
    fn folding_keeps_marks_on_the_shown_characters() {
        let field = Field::name("Caf\u{e9} \u{130}stanbul");
        assert_eq!(marked("CAF\u{c9}", &field), "Caf\u{e9}_________");
        assert!(score("stanbul", &field).is_some());
        assert!(Query::parse("  \t ").is_empty());
    }
}
