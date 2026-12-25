//! Searching for players by what's typed (the ONI RCON package's P11): Vergil's own syntax kept (a name, a player ID or
//! its start, `#n`, `@n`, each where it's read already), with fields added (`name:`, `tag:`, `team:`, `server:`,
//! `id:`) and names found through a typo or two. Behaviour from ONI RCON's spec, `design/oni-rcon/03` ("Find a player
//! across every server"); its `@tag` is `tag:` here, as `@n` is Vergil's.
//!
//! - **Terms** are split at spaces; `"…"` or `'…'` keep a phrase whole (a quote still being typed is let go of, so the
//!   search keeps working mid-word). **Every term must match the same player.**
//! - `name:`, `tag:` (their service tag), `team:` and `server:` match what that field holds anywhere in it; `id:` the
//!   start of their player ID. An empty value matches nobody; a field Vergil doesn't know (`re:zero`) is a plain term.
//! - **A plain term** matches the name anywhere in it, or the start of the player ID from 5 characters on, as the
//!   window's search did.
//! - **A near name** matches too, never an ID or a tag: a term of 4 to 7 characters one edit away, of 8 or more two
//!   (an edit is a letter in, out, changed, or two neighbours swapped), against the whole name or a word of it.
//!   "sentinal" finds "Sentinel"; "mav" finds no "max" (under 4).
//! - **Each match scores** its edits (0 for one found as typed): fewer edits first.
//!
//! Pure: the caller hands in the players. Nothing here acts: a near name is only ever offered.

use crate::text::plain;

/// A field a term can name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    /// Their name.
    Name,
    /// Their service tag.
    Tag,
    /// Their team (`red`).
    Team,
    /// The server they're on.
    Server,
    /// Their player ID's start.
    Id,
}

impl Field {
    fn parse(word: &str) -> Option<Field> {
        match word {
            "name" => Some(Field::Name),
            "tag" => Some(Field::Tag),
            "team" => Some(Field::Team),
            "server" => Some(Field::Server),
            "id" => Some(Field::Id),
            _ => None,
        }
    }
}

/// One term of a search: a field and its value, or a plain term; its text folded as names are compared.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Term {
    /// The field it names, if any.
    pub field: Option<Field>,
    /// What it holds, folded ([`plain`]).
    pub text: String,
}

/// What a player is searched by. Empty where it isn't known (someone not on has no team or server).
#[derive(Clone, Copy, Debug, Default)]
pub struct Searched<'a> {
    /// Their name.
    pub name: &'a str,
    /// Other names they've gone by.
    pub names: &'a [String],
    /// Their service tag.
    pub tag: &'a str,
    /// Their team.
    pub team: &'a str,
    /// The server they're on.
    pub server: &'a str,
    /// Their player ID.
    pub id: &'a str,
}

/// The terms of what's typed.
pub fn terms(query: &str) -> Vec<Term> {
    let quotes = query.chars().filter(|c| matches!(c, '"' | '\'')).count();
    let mut words: Vec<String> = Vec::new();
    if quotes % 2 == 1 {
        // A quote still being typed: every quote let go of, the words as they are
        words.extend(query.replace(['"', '\''], " ").split_whitespace().map(str::to_owned));
    } else {
        let mut word = String::new();
        let mut open: Option<char> = None;
        for c in query.chars() {
            match open {
                Some(quote) if c == quote => open = None,
                Some(_) => word.push(c),
                None if matches!(c, '"' | '\'') && (word.is_empty() || word.ends_with(':')) => open = Some(c),
                None if c.is_whitespace() => {
                    if !word.trim().is_empty() {
                        words.push(std::mem::take(&mut word));
                    }
                    word.clear();
                }
                None => word.push(c),
            }
        }
        if !word.trim().is_empty() {
            words.push(word);
        }
    }
    words
        .into_iter()
        .map(|word| match word.split_once(':') {
            Some((head, value)) if Field::parse(&head.to_lowercase()).is_some() => {
                let field = Field::parse(&head.to_lowercase());
                let value = value.trim().trim_matches(|c| c == '"' || c == '\'');
                Term { field, text: plain(value) }
            }
            _ => Term { field: None, text: plain(&word) },
        })
        .collect()
}

/// Whether any term names a field.
pub fn has_fields(terms: &[Term]) -> bool {
    terms.iter().any(|t| t.field.is_some())
}

/// How many edits a term of this many characters may be from a name: none under 4 or over 64, 1 to 7, 2 from 8.
pub fn allowance(chars: usize) -> usize {
    match chars {
        4..=7 => 1,
        8..=64 => 2,
        _ => 0,
    }
}

/// The edits between two texts (a letter in, out or changed, or two neighbours swapped: each 1), if `most` or fewer.
pub fn edits(a: &[char], b: &[char], most: usize) -> Option<usize> {
    if a.len().abs_diff(b.len()) > most {
        return None;
    }
    let width = b.len() + 1;
    let mut rows = vec![vec![0usize; width]; a.len() + 1];
    for (j, cell) in rows[0].iter_mut().enumerate() {
        *cell = j;
    }
    for i in 1..=a.len() {
        rows[i][0] = i;
        let mut best = rows[i][0];
        for j in 1..=b.len() {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            let mut d = (rows[i - 1][j] + 1).min(rows[i][j - 1] + 1).min(rows[i - 1][j - 1] + cost);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                d = d.min(rows[i - 2][j - 2] + 1);
            }
            rows[i][j] = d;
            best = best.min(d);
        }
        if best > most {
            return None; // every way on is further
        }
    }
    let d = rows[a.len()][b.len()];
    (d <= most).then_some(d)
}

/// How near a term is to a name (both folded): the fewest edits to the whole name or to one of its words (runs of
/// letters, digits and `_`), within the term's [`allowance`]. `None`: not near.
pub fn near(term: &str, name: &str) -> Option<usize> {
    let term: Vec<char> = term.chars().collect();
    let most = allowance(term.len());
    if most == 0 || name.is_empty() {
        return None;
    }
    let mut candidates: Vec<Vec<char>> = vec![name.chars().collect()];
    candidates.extend(name.split(|c: char| !(c.is_alphanumeric() || c == '_')).filter(|w| !w.is_empty()).map(|w| w.chars().collect()));
    candidates.into_iter().filter(|c| c.len() <= 64).filter_map(|c| edits(&term, &c, most)).min()
}

/// One term's score for a name: 0 found as typed, else its edits; `None` if neither.
fn name_score(term: &str, name: &str) -> Option<usize> {
    let name = plain(name);
    if name.contains(term) { Some(0) } else { near(term, &name) }
}

/// A player's score for every term (the sum of each's: fewer is nearer), or `None` when one term doesn't match.
pub fn score(terms: &[Term], player: &Searched<'_>) -> Option<usize> {
    let mut total = 0;
    for term in terms {
        if term.text.is_empty() {
            return None; // `tag:` with nothing: nobody
        }
        let names = || std::iter::once(player.name).chain(player.names.iter().map(String::as_str));
        let id = player.id.to_lowercase();
        let found = match term.field {
            Some(Field::Name) => names().filter_map(|n| name_score(&term.text, n)).min(),
            Some(Field::Tag) => plain(player.tag).contains(&term.text).then_some(0),
            Some(Field::Team) => plain(player.team).contains(&term.text).then_some(0),
            Some(Field::Server) => plain(player.server).contains(&term.text).then_some(0),
            Some(Field::Id) => id.starts_with(&term.text).then_some(0),
            None => {
                let by_id = (term.text.chars().count() >= 5 && id.starts_with(&term.text)).then_some(0);
                by_id.or_else(|| names().filter_map(|n| name_score(&term.text, n)).min())
            }
        };
        total += found?;
    }
    Some(total)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn player<'a>(name: &'a str, tag: &'a str, team: &'a str, server: &'a str, id: &'a str) -> Searched<'a> {
        Searched { name, names: &[], tag, team, server, id }
    }

    #[test]
    fn terms_split_at_spaces_and_quotes_keep_a_phrase() {
        let t = terms("team:red \"Master Chief\" server:'LZ Forge' re:zero");
        assert_eq!(t[0], Term { field: Some(Field::Team), text: "red".into() });
        assert_eq!(t[1], Term { field: None, text: "master chief".into() });
        assert_eq!(t[2], Term { field: Some(Field::Server), text: "lz forge".into() });
        assert_eq!(t[3], Term { field: None, text: "re:zero".into() }, "a field Vergil doesn't know is a plain term");
        assert_eq!(terms("name:\"Master Chief\"")[0], Term { field: Some(Field::Name), text: "master chief".into() });
        // A quote still being typed: let go of
        assert_eq!(terms("\"Master Chi").len(), 2);
        assert!(terms("   ").is_empty());
    }

    #[test]
    fn a_typo_or_two_finds_a_name_by_its_length() {
        assert_eq!(near("sentinal", "sentinel"), Some(1));
        assert_eq!(near("mav", "max"), None, "under 4: as typed only");
        assert_eq!(near("brovo", "bravo"), Some(1));
        assert_eq!(near("bravo", "barvo"), Some(1), "two neighbours swapped are one edit");
        assert_eq!(near("brvoa", "bravo"), None, "two edits at 5 letters");
        assert_eq!(near("sentnial", "sentinel"), Some(2), "two edits at 8");
        assert_eq!(near("chief", "master chef"), Some(1), "a word of the name");
        assert_eq!(near("bravo", ""), None);
    }

    #[test]
    fn every_term_must_match_the_same_player_and_fields_narrow_it() {
        let id = "1a2b3c4d".repeat(8);
        let bravo = player("Bravo", "LZ", "Red", "Alpha", &id);
        assert_eq!(score(&terms("bravo"), &bravo), Some(0));
        assert_eq!(score(&terms("brovo team:red"), &bravo), Some(1));
        assert_eq!(score(&terms("bravo team:blue"), &bravo), None);
        assert_eq!(score(&terms("tag:lz server:alp"), &bravo), Some(0));
        assert_eq!(score(&terms("id:1a2b"), &bravo), Some(0), "id: is its start, any length");
        assert_eq!(score(&terms("1a2b"), &bravo), None, "a plain term is an ID's start from 5 characters on");
        assert_eq!(score(&terms("1a2b3"), &bravo), Some(0));
        assert_eq!(score(&terms("tag:"), &bravo), None, "an empty value: nobody");
        assert_eq!(score(&terms("tag:lgg"), &bravo), None, "a tag is never near");
        assert_eq!(score(&[], &bravo), Some(0), "nothing typed: everyone");
    }

    #[test]
    fn a_name_they_went_by_before_counts_too() {
        let names = vec!["Old Bravo".to_owned()];
        let bravo = Searched { name: "Newname", names: &names, ..Searched::default() };
        assert_eq!(score(&terms("old"), &bravo), Some(0));
        assert_eq!(score(&terms("name:bravo"), &bravo), Some(0));
    }

    #[test]
    fn edits_stop_early_once_every_way_on_is_too_far() {
        let a: Vec<char> = "abcdefgh".chars().collect();
        let b: Vec<char> = "zzzzzzzz".chars().collect();
        assert_eq!(edits(&a, &b, 2), None);
        assert_eq!(edits(&a, &a, 0), Some(0));
    }
}
