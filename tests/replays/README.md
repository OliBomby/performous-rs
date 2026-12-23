# Recorded games for the replay test

Run `cargo test --locked --lib replays` to check the recordings. The Rust
tests in `src/replays.rs` run every player in every JSON report through the
band or dance engine. Each frame must match the recorded score, streak,
longest streak and star meter. Frames without a state change must retain
the previous result. For each of the 14 recordings the tests check two
hashes across all frames. The first uses the scripted input times. The
second drops them and scores each input at its enclosing frame time.

The input times come from the deterministic player scripts in `generate/`.
Each button and value was matched in order to the original recording
and checked against its enclosing frame. The original frame boundaries,
draws and controls are unchanged.

The sandbox installs Python through `mise.toml` for the two fixture generators.
To regenerate the synthetic charts and player inputs in a scratch directory,
run these commands from the repository root.

```sh
mise exec -- python3 tests/replays/generate/gen.py target/replays
mise exec -- python3 tests/replays/generate/gen_dance.py target/replays
```

Version 1 input events use `["i", button, value, whammy, song_seconds]`.
The optional last field is the calibrated song position at the input, in
the same time base as the frame. Dance resolves stops at each input.
Older reports omit this field and use the enclosing frame time. Older
readers can ignore the extra field but will score at frame time.

When a song starts before the audio clock is ready, the recorder writes a
JSON `null` for the unavailable song time. The replay restores that value
to NaN and still processes every input during the frame.

Band scoring advances on song time. The old `d` draw markers and wall
timestamps are optional for playback. New recordings omit draw markers. The tests also strip both and
require identical frame hashes. Older reports include a random component
in the recorded whammy impulse, which the replay uses directly.

The four guitar and bass recordings use song time for sustain points and
star meter credit. Early hits start earning credit at the charted onset.
A release settles the interval since the last frame, and picking a hammer-on
keeps the existing hold progress. The inputs and timestamps are unchanged.

In B-guitar-hard-sloppy the player skips chords at 55.50 and 67.25 seconds.
Each following hit starts a new streak of one. The longest streak is 12.

## What they play

### Guitar, bass and drums

Two generated songs (`generate/gen.py`): guitar, bass and drums charts in four difficulties with
chords, tappable runs, sustains, a solo, drum fills, toms and cymbals. Song B ends with a Big Rock
Ending. Scripted players, one per game:

| Game | Plays |
|------|-------|
| A-guitar-expert-good | ±25 ms timing, hammer-ons and pull-offs, whammy on sustains, GodMode (and a second press while active) |
| A-bass-medium-sloppy | joystick; misses, early/late hits, wrong and extra frets, extra picks, released sustains |
| A-drums-expert-good | pro drums: toms and cymbals, drum fills that activate GodMode |
| A-drums-hard-sloppy | pro drums: misses, wrong pads, tom instead of cymbal, double hits, slow fills |
| B-guitar-hard-sloppy | no miss penalty, sloppy, Big Rock Ending |
| B-guitar-kids-sloppy | kids difficulty with the miss penalty (half the points), Big Rock Ending |
| B-drums-expert-good-lefty | lefty mode, not pro drums, Big Rock Ending |
| B-drums-easy-sloppy | easy, sloppy, an unfinished fill |

Song A uses an input delay of 80 ms and the miss penalty, song B neither (except for the kids game).
Notes under the drum fills and the Big Rock Ending give free points; the BRE bonus needs the last
chord, after the fill. Every game starts on the default difficulty and then changes it, like a
player would in the join menu.

### Dance

Two generated StepMania songs (`generate/gen_dance.py`) with taps, jumps, holds, rolls, mines and
lifts. Song C plays at 120 BPM and uses the miss penalty and an input delay of 80 ms; song D plays at
150 BPM with two stops (one right on a note) and neither. Scripted dancers, one per game:

| Game | Plays |
|------|-------|
| C-dance-single-hard-good | ±30 ms timing, holds held to the end, no mines |
| C-dance-single-challenge-sloppy | joystick; misses, ±120 ms timing, wrong and extra steps, holds released early, steps on mines |
| C-dance-double-medium-good | 8 panels |
| D-dance-single-beginner-sloppy | joystick, sloppy, through the stops |
| D-dance-single-hard-fast | up to 80 ms off, so that presses fall in the window of a neighbouring note |
| D-dance-solo-medium-sloppy | 6 panels, sloppy |

In D-dance-single-hard-fast the press near the tap at 34 seconds also
triggers the mine at 33.8 seconds. That mine breaks the 97-step streak.

The dance rules have no randomness and no animated values: the replay must match exactly.

## Audio format transition

The synthetic recording `channel-change.aac` exercises both directions of
a channel count and sample rate change within one song. The decoder test
checks the pitch of all three sections. To recreate it in a temporary
directory, run the following commands and copy the result here.

```sh
ffmpeg -f lavfi -i 'aevalsrc=0.35*sin(2*PI*440*t)|0.1*sin(2*PI*440*t):s=48000:d=0.2' -c:a aac -b:a 64k -f adts stereo.aac
ffmpeg -f lavfi -i 'sine=frequency=220:sample_rate=44100:duration=0.2' -c:a aac -b:a 40k -f adts mono.aac
cat stereo.aac mono.aac stereo.aac > channel-change.aac
```

The synthetic `reordered.avi` contains 25 H.264 frames at 25 fps. The AVI
packets have decode timestamps only. The video reader must display every
frame in order, including the last delayed pictures, on both passes.

```sh
ffmpeg -f lavfi -i testsrc2=s=64x48:r=25 -frames:v 25 -c:v libx264 \
  -bf 3 -x264-params b-adapt=0:threads=1 -f avi reordered.avi
```
