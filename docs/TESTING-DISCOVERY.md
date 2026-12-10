# Testing Discovery Radio against the live services

Discovery Radio gets its similarity data from **ListenBrainz** (Labs API) and
**MusicBrainz**. Both are free and open, and need no account or key. The live checks
below run the real pipeline against them, so you can confirm it works on your
connection.

## What was verified while building 0.13.0

All runs were against the live services, from the build environment, in December 2026.

* `cargo test -p aqua-radio --release --test discovery_live -- --ignored --nocapture`
  * Radiohead "Karma Police": 28/28 checks passed. The median ListenBrainz listener count
    of the recommendations falls from ~197,000 at 0 % to ~475 at 100 % Discovery
    Strength.
  * Daft Punk "Get Lucky", Miles Davis "So What", Sabrina Carpenter "Espresso": 27/27
    each.
  * An invented song is reported as "not found" rather than given made-up
    recommendations.
* The desktop app with a 28-song local library and `--radio`: 15 related songs were
  queued from "ListenBrainz track similarity + ListenBrainz artist similarity". Unrelated
  songs in the library (Taylor Swift, Bach, Miles Davis) were not picked for a Radiohead
  seed. Right-click › Why this song showed the real reason, and Not interested removed the
  song and refilled the queue.
* **Not verified here:** resolving recommendations to Spotify tracks. That needs a
  Spotify Premium sign-in, which the build environment doesn't have. The self-test
  reports the ListenBrainz MBID → Spotify mapping for the seed, but only as information.

## Running the checks yourself

Each of these runs the same `radio::self_test`:

* **In the app:** Settings › Discovery Radio › Providers › *Live self-test*. Enter an
  artist and a title, then click **Run self-test**. The report is also saved to the data
  folder.
* **Command line:** `aqua-glass.exe --radio-selftest "Radiohead" "Karma Police"`
* **From source:** `cargo test -p aqua-radio --release --test discovery_live -- --ignored --nocapture`

The self-test:

1. identifies the song in MusicBrainz (ISRC first, then a text search; matches are ranked
   by ListenBrainz popularity and checked for duration);
2. checks that ListenBrainz returns similar recordings that reference the song with
   positive scores, and similar artists;
3. builds a list at 0, 25, 50, 75 and 100 % Discovery Strength. At each level it checks:
   * there are at least 10 recommendations;
   * the song itself is never recommended;
   * every recommendation has a reason backed by real data;
   * there are no live, remix, cover, karaoke or similar versions;
4. checks that the levels really differ: 0 % and 100 % recommend mostly different
   artists, and 100 % leans towards less-listened recordings;
5. prints the top recommendations at each level, with listener counts and reasons.

Requests are paced at 1 per second per service and identify themselves as
`AquaGlass/<version> ( https://github.com/Cricket312/aqua-glass )`, so a full self-test
takes about 30–60 s.
