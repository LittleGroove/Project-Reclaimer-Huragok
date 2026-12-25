//! Server names shortened by a shared community tag (P37, as picked): what tells the servers apart is the label,
//! the community's tag a chip beside it. Behaviour from ONI RCON's spec, `design/oni-rcon/03` ("Server name
//! shortening"), written here from that description, with one change for P37's "tag below": a start every name
//! shares ("LZ · ", "Spartan Hub | ") isn't dropped but becomes the tag.

/// What a row shows for a server: its label, and the community tag that moved off it (if any).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Short {
    /// What tells it apart: `Big Team`.
    pub label: String,
    /// Its community's tag, shown as a chip: `LZ`.
    pub tag: Option<String>,
}

const SEPARATORS: [&str; 5] = [" · ", " | ", " - ", " — ", ": "];

/// What's trimmed off a label's or a tag's ends.
fn trimmed(text: &str) -> String {
    text.trim_matches(|c: char| c == ' ' || c == '|' || c == '·' || c == '-' || c == '—' || c == ':').to_string()
}

/// Each name's label and tag, the names as their servers report them.
pub fn shorten(names: &[&str]) -> Vec<Short> {
    // 1. A start every name shares is cut, back to just after its last space or bar (only with two or more names);
    //    what's cut is their tag
    let mut distinct: Vec<&str> = names.to_vec();
    distinct.sort();
    distinct.dedup();
    let cut = if distinct.len() >= 2 {
        let first: Vec<char> = distinct[0].chars().collect();
        let mut common = first.len();
        for name in &distinct[1..] {
            common = common.min(first.iter().zip(name.chars()).take_while(|(a, b)| **a == *b).count());
        }
        let prefix: String = first[..common].iter().collect();
        prefix.rfind([' ', '|']).map_or(0, |at| prefix[..=at].chars().count())
    } else {
        0
    };
    let shared_tag = (cut > 0).then(|| trimmed(&names[0].chars().take(cut).collect::<String>())).filter(|tag| !tag.is_empty());
    let rests: Vec<String> = names
        .iter()
        .map(|name| {
            let rest = trimmed(&name.chars().skip(cut).collect::<String>());
            if rest.is_empty() { name.to_string() } else { rest }
        })
        .collect();
    // 2. Otherwise a tag before a separator, near the start
    let split: Vec<(Option<String>, String)> = rests
        .iter()
        .map(|name| {
            if shared_tag.is_some() {
                return (shared_tag.clone(), name.clone());
            }
            let found = SEPARATORS
                .iter()
                .filter_map(|sep| name.find(sep).map(|at| (at, *sep)))
                .filter(|(at, _)| (1..=24).contains(&name[..*at].chars().count()))
                .min_by_key(|(at, _)| *at);
            match found {
                Some((at, sep)) if !name[at + sep.len()..].trim().is_empty() => {
                    (Some(name[..at].trim().to_string()), name[at + sep.len()..].trim().to_string())
                }
                _ => (None, name.clone()),
            }
        })
        .collect();
    // 3. A tag moves off only when two or more servers share it
    let mut shorts: Vec<Short> = split
        .iter()
        .zip(names)
        .map(|((tag, label), whole)| {
            let shared = tag.as_ref().is_some_and(|tag| split.iter().filter(|(other, _)| other.as_ref() == Some(tag)).count() >= 2);
            if shared { Short { label: label.clone(), tag: tag.clone() } } else { Short { label: whole.to_string(), tag: None } }
        })
        .collect();
    // 4. Two servers left with one label: those with a tag get it back in their label
    let labels: Vec<String> = shorts.iter().map(|s| s.label.clone()).collect();
    for short in &mut shorts {
        if labels.iter().filter(|label| **label == short.label).count() >= 2
            && let Some(tag) = short.tag.take()
        {
            short.label = format!("{tag} · {}", short.label);
        }
    }
    shorts
}

#[cfg(test)]
mod tests {
    use super::*;

    fn short(label: &str, tag: Option<&str>) -> Short {
        Short { label: label.into(), tag: tag.map(str::to_string) }
    }

    #[test]
    fn a_shared_start_is_cut_back_to_a_space_or_a_bar_and_becomes_the_tag() {
        let names = ["Spartan Hub | OCE Big Team", "Spartan Hub | OCE Lockout", "Spartan Hub | US Swat"];
        let hub = Some("Spartan Hub");
        assert_eq!(shorten(&names), [short("OCE Big Team", hub), short("OCE Lockout", hub), short("US Swat", hub)]);
        let oce = Some("Spartan Hub | OCE");
        assert_eq!(shorten(&names[..2]), [short("Big Team", oce), short("Lockout", oce)]);
        // A community's servers: "LZ Forge" and "LZ Firefight" are Forge and Firefight, LZ their tag
        assert_eq!(shorten(&["LZ Forge", "LZ Firefight"]), [short("Forge", Some("LZ")), short("Firefight", Some("LZ"))]);
        // No space or bar in what they share: nothing cut
        assert_eq!(shorten(&["Clan-One", "Clan-Two"]), [short("Clan-One", None), short("Clan-Two", None)]);
        // One server: its name as it is
        assert_eq!(shorten(&["LZ · Big Team"]), [short("LZ · Big Team", None)]);
    }

    #[test]
    fn a_tag_two_servers_share_moves_off_their_labels_unless_it_keeps_two_apart() {
        let names = ["ALPHA · Big Team", "ALPHA · Snipers", "BRAVO · Swat"];
        assert_eq!(shorten(&names), [short("Big Team", Some("ALPHA")), short("Snipers", Some("ALPHA")), short("BRAVO · Swat", None)]);
        let names = ["ALPHA · Big Team", "ALPHA · Snipers", "BRAVO · Big Team", "BRAVO · Swat"];
        assert_eq!(
            shorten(&names),
            [short("ALPHA · Big Team", None), short("Snipers", Some("ALPHA")), short("BRAVO · Big Team", None), short("Swat", Some("BRAVO"))]
        );
        // An example: "LZ · Big Team" shows as Big Team with LZ as a chip
        assert_eq!(shorten(&["LZ · Big Team", "LZ · Forge"]), [short("Big Team", Some("LZ")), short("Forge", Some("LZ"))]);
    }
}
