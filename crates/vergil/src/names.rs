//! Players' names (the Python version's `AutoMod.name_hit`, `name_to_ask_about` and `name_rules`).
//!
//! - **A banned name** (`banned_names`), disguised or not, is kicked on every join until it changes; no strike. Each
//!   banned name is matched as one listed word in chat is: whole words, a `*` at either end lifting that end (`*lic*`
//!   catches Alice).
//! - **A name with a rule's word in it** (rules that catch names, [`NameMatch`] saying how) is kicked the same way,
//!   unless that rule only reports.
//! - **A name with only a reporting rule's word** isn't kicked: the staff are asked whether to ban it or allow it
//!   ([`NameVerdict::Ask`]), until they allow it (`names_allowed`, by [`plain_name`]).

use std::collections::HashSet;

use crate::matcher::{Entry, Hit, Matcher, Mode, NameMatch};
use crate::rules::{RuleId, RuleSet};
use crate::text::{plain_name, strip};

/// A row of `banned_names`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BannedName {
    pub id: i64,
    /// As written: a player's name, or with a `*` at either end.
    pub name: String,
}

/// What's done about a name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NameVerdict {
    /// A banned name: kicked until it changes (the hit's `rule` is the banned name's id).
    Banned(Hit),
    /// A rule's word: kicked until it changes, no strike.
    Word(Hit),
    /// Only a reporting rule's word: the staff are asked.
    Ask(Hit),
    Fine,
}

/// The banned names, the rules' words as they catch names, and the names the staff allowed.
pub struct NameCheck {
    banned: Matcher,
    words: Option<Matcher>,
    reporting: HashSet<RuleId>,
    allowed: HashSet<String>,
}

impl NameCheck {
    /// `how` is `None` when the rules' words don't apply to names ([automod] `check_names` off); `allowed` are the
    /// names the staff allowed, as `names_allowed.folded` keeps them ([`plain_name`]).
    pub fn new(
        banned: &[BannedName],
        rules: &RuleSet,
        how: Option<NameMatch>,
        allowed: impl IntoIterator<Item = String>,
    ) -> NameCheck {
        let banned = Matcher::new(
            Mode::Chat,
            banned.iter().map(|b| Entry { id: b.id, words: vec![strip(&b.name).to_owned()], exceptions: Vec::new() }),
        );
        let words = how.map(|how| Matcher::names(rules, how));
        let reporting = rules.rules().iter().filter(|r| r.report_only).map(|r| r.id).collect();
        NameCheck { banned, words, reporting, allowed: allowed.into_iter().collect() }
    }

    /// What's done about this name.
    pub fn judge(&self, name: &str) -> NameVerdict {
        if let Some(hit) = self.banned.find(name).into_iter().next() {
            return NameVerdict::Banned(hit);
        }
        let Some(words) = &self.words else { return NameVerdict::Fine };
        let (asks, kicks): (Vec<Hit>, Vec<Hit>) =
            words.find(name).into_iter().partition(|hit| self.reporting.contains(&hit.rule));
        if let Some(hit) = kicks.into_iter().next() {
            return NameVerdict::Word(hit);
        }
        match asks.into_iter().next() {
            Some(hit) if !self.allowed.contains(&plain_name(name)) => NameVerdict::Ask(hit),
            _ => NameVerdict::Fine,
        }
    }
}
