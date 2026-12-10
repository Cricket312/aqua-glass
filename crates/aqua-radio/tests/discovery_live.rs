//! Live checks against the real ListenBrainz / MusicBrainz services. Ignored by
//! default (needs network; no key or account):
//!
//!     cargo test -p aqua-radio --release --test discovery_live -- --ignored --nocapture
//!
//! Without a Rust toolchain, the released exe runs the same checks:
//!     aqua-glass.exe --radio-selftest "Radiohead" "Karma Police"

use aqua_radio::discovery::Live;
use aqua_radio::self_test;

#[test]
#[ignore]
fn live_well_known_song() {
    let r = self_test(&Live, "Radiohead", "Karma Police", &[]);
    println!("{}", r.report);
    assert!(r.ok(), "{} checks failed", r.failed);
}

#[test]
#[ignore]
fn live_other_genres() {
    for (a, t) in [("Daft Punk", "Get Lucky"), ("Miles Davis", "So What"), ("Sabrina Carpenter", "Espresso")] {
        let r = self_test(&Live, a, t, &[]);
        println!("{}", r.report);
        assert!(r.ok(), "{a} — {t}: {} checks failed", r.failed);
    }
}

#[test]
#[ignore]
fn live_unknown_song_is_handled() {
    // a nonsense seed must not crash or invent anything
    let r = self_test(&Live, "zzqx no such artist 9431", "nothing at all", &[]);
    println!("{}", r.report);
    assert!(!r.ok() && r.report.contains("seed found in MusicBrainz"));
}
