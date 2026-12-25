//! What the server logs about mods and content it can't use, each as 0.9.21 writes it (the content line from a live
//! server's log).

use serverlog::*;

use crate::harness::*;

#[test]
fn what_the_server_logs_about_mods_it_cant_use_becomes_events() {
    let cases = [
        ("05:58:15 Left out of the Forge library: Arena, Mesa.", ModKind::Forge { maps: some("Arena, Mesa"), map: None, reason: None }),
        (
            r"00:56:15 Skipped content file C:\Users\x\LocalFiles\Halo3\GameType\7ef5.bin: Expected an MCC BLF variant file",
            ModKind::Content { path: s(r"C:\Users\x\LocalFiles\Halo3\GameType\7ef5.bin"), reason: s("Expected an MCC BLF variant file") },
        ),
        ("Customization mod RAMP Spartan left out: has no model", ModKind::Characters { name: some("RAMP Spartan"), reason: some("has no model") }),
        ("No customization mod is named Elites: its characters are left out.", ModKind::Characters { name: some("Elites"), reason: None }),
        (
            "Customization: could not dress a player's character: no such armour",
            ModKind::Characters { name: None, reason: some("no such armour") },
        ),
        (
            "Mod package Canyon left out: A mod package holds a file it may not share: x.exe",
            ModKind::Package { name: s("Canyon"), reason: s("A mod package holds a file it may not share: x.exe") },
        ),
        ("Too many custom maps; 3 left out.", ModKind::MapSlots { count: Some(3) }),
        ("Too many custom maps for one session", ModKind::MapSlots { count: None }),
        (
            "Custom map Arena (map ID 7000) shares its engine index with another custom map; left out.",
            ModKind::MapId { name: some("Arena (map ID 7000)"), maps: None },
        ),
        ("Maps whose scenario declares no map ID are unavailable: Arena, Mesa.", ModKind::MapId { name: None, maps: some("Arena, Mesa") }),
        (
            "Left out the Forge objects of the mod map Arena: its data could not be read",
            ModKind::Forge { maps: None, map: some("Arena"), reason: some("its data could not be read") },
        ),
        (
            "Alpha: this server's games use mods it does not share (Canyon). Players who lack them cannot join, or see Halo \
             3's own characters in place of a customization mod's. Turn on Share mod files.",
            ModKind::NotShared { name: s("Canyon") },
        ),
        ("This server's game has more Forge objects, characters and mods than a join can carry", ModKind::TooBig),
        ("Characters not offered: the pack is too big.", ModKind::Packs { reason: s("the pack is too big") }),
    ];
    for (line, kind) in cases {
        // The text without the clock
        let text = if line.as_bytes().get(2) == Some(&b':') { &line[9..] } else { line };
        assert_eq!(log(line), Some(LogEvent::ModProblem(ModProblem { kind, text: s(text) })), "{line}");
    }
    // 0.10's content line, under no tag (a 0.10.10 log)
    assert!(matches!(
        log_on("0.10.10", r"Skipped content file c:\steam\workshop\content\976730\1\maps\fonts\font_package.bin: Expected an MCC BLF variant file"),
        Some(LogEvent::ModProblem(ModProblem { kind: ModKind::Content { .. }, .. }))
    ));
}

#[test]
fn a_refused_cache_and_forge_noise_are_not_mod_problems() {
    // A refused join's reason could say anything: "Refused …" lines are never the server's own here
    assert_eq!(log("05:58:15 Refused custom cache data of guardian (validation kind 1)."), None);
    assert_eq!(log("05:58:15 Forge slots: deleted map objects' slots can be reused"), None);
    assert_eq!(ModKind::TooBig.word(), "too_big");
}
