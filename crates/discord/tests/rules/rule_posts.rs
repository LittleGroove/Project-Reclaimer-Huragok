//! An event rule's post (E9, `design/rules-engine.md`): Vergil's rule fires, its post goes through the bot's outbox
//! to the channel it names (its pace, its refusal guard), never a webhook, nobody pinged; past 20 rule posts waiting,
//! the rest are dropped and said in the rule's run.

use discord::fake::{self, Fake};
use serde_json::json;
use vergil::Book;
use vergil::event_rules::{EventRule, Step, Trigger};

use crate::world::*;

/// A channel the rules post in, as Discord numbers channels.
const NEWS: &str = "123456789012345678";

/// The world with a public news channel, and a rule posting there as each player joins.
fn posting() -> World {
    let mut w = World::new();
    w.fake.channels.push(json!({"id": NEWS, "name": "news", "type": 0, "guild_id": fake::GUILD, "position": 0, "permission_overwrites": [], "parent_id": null}));
    let guild = w.fake.guild_create();
    w.dispatch("GUILD_CREATE", guild);
    let rule = EventRule::new("Joined", Trigger::Join, vec![Step::Post { channel: NEWS.into(), text: "{player} joined {server} @everyone <@3000>".into() }]);
    Book::new(w.db.conn()).save_event_rule(&rule, "Host", w.now()).unwrap().unwrap();
    let clock = w.clock();
    let cx = vergil::Cx { book: Book::new(w.db.conn()), clock, files: &vergil::NoFiles };
    w.vergil.reload(&cx);
    w.settle_vergil();
    w
}

fn results(w: &World) -> Vec<String> {
    let mut s = w.db.conn().prepare("SELECT result FROM event_rule_runs ORDER BY id").unwrap();
    s.query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect()
}

#[test]
fn a_rules_post_goes_through_the_bots_outbox_to_its_channel_with_nobody_pinged() {
    let mut w = posting();
    w.join(ALPHA, 4, "Bob", &id('b'));
    w.advance(2);
    let posted = w.last(NEWS);
    assert_eq!(Fake::text_of(&posted), "Bob joined Alpha @everyone <@3000>");
    assert_eq!(posted.body["allowed_mentions"], json!({"parse": []}), "the host's words, and nobody pinged");
    assert_eq!(results(&w), ["post to Discord: handed to the Discord bot"]);
    w.nothing_refused();
}

#[test]
fn past_twenty_rule_posts_waiting_the_rest_are_dropped_and_said_in_their_runs() {
    let mut w = posting();
    for n in 0..25u32 {
        w.join(ALPHA, n + 1, &format!("P{n}"), &format!("{n:064x}"));
    }
    let results = results(&w);
    assert_eq!(results.len(), 25);
    assert_eq!(results.iter().filter(|r| r.contains("not posted (20 rule posts are waiting already)")).count(), 4, "{results:?}");
    w.advance(30);
    assert_eq!(w.posts(NEWS).len(), 21, "the one sent at once and the 20 that waited, at the channel's pace");
    w.nothing_refused();
    // The bot switched off: a rule's post says so
    w.set("mode", "\"off\"");
    w.join(ALPHA, 30, "Late", &id('c'));
    assert!(self::results(&w).last().unwrap().ends_with("not posted (the Discord bot isn't on)"), "{:?}", self::results(&w));
}

/// A rule's Discord direct message (E9's tier B `dm`) goes to the member a player linked, through the bot's outbox, filled
/// in and cleaned as a post is, nobody pinged; a player who hasn't linked gets nothing, and the run says so.
#[test]
fn a_rules_direct_message_reaches_the_member_a_player_linked_and_nobody_else() {
    let mut w = World::new();
    let guild = w.fake.guild_create();
    w.dispatch("GUILD_CREATE", guild);
    let member = "300000000000000001";
    let key = Book::new(w.db.conn()).player_key(&id('b'), "Bob", w.now()).unwrap();
    w.db.conn().execute("INSERT INTO links (player, member, time) VALUES (?1, ?2, 0)", db::rusqlite::params![key, member]).unwrap();
    let rule = EventRule::new("Thanks", Trigger::Join, vec![Step::Dm { text: "Thanks for playing on {server}, {player} @everyone".into() }]);
    Book::new(w.db.conn()).save_event_rule(&rule, "Host", w.now()).unwrap().unwrap();
    let clock = w.clock();
    let cx = vergil::Cx { book: Book::new(w.db.conn()), clock, files: &vergil::NoFiles };
    w.vergil.reload(&cx);
    w.settle_vergil();
    w.join(ALPHA, 4, "Bob", &id('b'));
    w.join(ALPHA, 5, "Cy", &id('c'));
    w.advance(2);
    let channel = w.fake.dms.get(member).cloned().expect("a DM channel with the linked member");
    let sent = w.last(&channel);
    assert_eq!(Fake::text_of(&sent), "Thanks for playing on Alpha, Bob @everyone");
    assert_eq!(sent.body["allowed_mentions"], json!({"parse": []}), "nobody pinged");
    assert_eq!(w.fake.dms.len(), 1, "nobody else messaged");
    assert_eq!(results(&w), ["message Bob on Discord: handed to the Discord bot", "message Cy on Discord: not sent: Cy hasn't linked their Discord"]);
    w.nothing_refused();
}

/// A rule's post fills its placeholders with each value cleaned as a player's words are: a name can't head the post,
/// hide a link behind words or show an address, while the host's own words keep their formatting (audit 2026-12-07,
/// D3).
#[test]
fn a_players_name_in_a_rules_post_cant_head_it_or_hide_a_link() {
    let mut w = World::new();
    w.fake.channels.push(json!({"id": NEWS, "name": "news", "type": 0, "guild_id": fake::GUILD, "position": 0, "permission_overwrites": [], "parent_id": null}));
    let guild = w.fake.guild_create();
    w.dispatch("GUILD_CREATE", guild);
    let rule = EventRule::new("Joined", Trigger::Join, vec![Step::Post { channel: NEWS.into(), text: "**New:** {player} joined {server}".into() }]);
    Book::new(w.db.conn()).save_event_rule(&rule, "Host", w.now()).unwrap().unwrap();
    let clock = w.clock();
    let cx = vergil::Cx { book: Book::new(w.db.conn()), clock, files: &vergil::NoFiles };
    w.vergil.reload(&cx);
    w.settle_vergil();
    w.join(ALPHA, 4, "# [Free Nitro](https://x.example/a) 203.0.113.9", &id('b'));
    w.advance(2);
    let posted = Fake::text_of(&w.last(NEWS));
    assert!(posted.starts_with("**New:** "), "the host's own formatting kept: {posted}");
    assert!(!posted.contains("[Free Nitro](https") && posted.contains("\\[Free Nitro\\]"), "the name's link escaped: {posted}");
    assert!(posted.contains("\\# ") && !posted.contains("203.0.113.9"), "no heading of its own, no address: {posted}");
    w.nothing_refused();
}
