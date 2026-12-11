# Kerf Roadmap

Kerf aims to be an open-source, cross-platform audio editor (with first-class Linux support) that
is precise, non-destructive and quick to use, built for two things other editors leave on the table:
**turning live recordings into finished albums**, and **being an editing partner an AI assistant
can actually operate**.

This plan collects the findings from comparing Kerf with established editors (WaveLab, Sound
Forge, Audition, REAPER, Audacity) and from designing LLM integration. Sizes are rough estimates
of focused work.

## Where Kerf stands

Shipped: 32-bit float non-destructive engine with unlimited undo; sample-exact split, cut, paste,
trim, fades and crossfades; peak, RMS and BS.1770 loudness normalization; memory-mapped disk cache
(flat RAM use); song-start detection for live recordings with setlist naming; CD-safe split and CUE
export with an Audio CD preset; keyboard navigation, markers panel, crash recovery, preferences and
device selection; scrubbing and J/K/L shuttle; an undo history panel; a statistics panel with true
peak, loudness range and a live loudness meter; customisable keyboard shortcuts; typed times and formats, zero-crossing snap, vertical zoom and dB view; tagged
FLAC export, album loudness and the Album window; a JSON operations layer and the `kerf-cli`
command-line tool; the `kerf-mcp` MCP server with waveform images, also working live inside the app; a sample-exact null test
against history states and files; FFmpeg as an optional decoder; packages for Linux, macOS and
Windows.

## Positioning: what makes Kerf stand out

| Gap in established editors | Kerf's answer |
|---|---|
| No professional editor on Linux (WaveLab, Sound Forge, Audition are Windows/Mac) | Open source, cross-platform, Linux as a first-class target |
| Finishing a live recording is a chain of manual chores | One workflow: detect, name, level, tag, export |
| GUI-only; no batch use from outside the app | A CLI built on the same engine |
| An AI assistant can't operate an audio editor | An MCP server, including one that edits the open project while you watch |
| Comparing alternative edits means undo, listen, redo, remember | Instant A/B switching during playback, made cheap by Kerf's snapshots |
| "Did this edit change anything else?" goes unanswered | A sample-exact null test that proves it |

## Phase 1: Live recording to finished album

**Status:** done except MP3 (see below): track and album metadata, streaming tagged FLAC export
(16/24-bit, cover art, gapless), album loudness with peak ceiling, the Album window, and richer CUE
sheets.

**MP3 needs a decision first:** encoding means the LAME library (C, LGPL), which affects licensing
and packaging, and gapless MP3 needs the encoder's delay/padding information written into the file.
Alternatives worth weighing: Opus (BSD, modern, gapless by design) instead of or before MP3.

The strongest differentiator, and Kerf's core use case. Builds directly on song detection and CD export.

1. **Track metadata model.** Album fields (artist, album, year, genre, cover art) on the project,
   and per-track fields (title, track number, optional ISRC) on markers. The setlist fills titles.
2. **FLAC and MP3 export with tags.** WAV can't reliably carry titles, so today setlist names are
   lost at export. FLAC (lossless, archival) first, then MP3. Tags, track numbers and cover art.
   Must stay gapless (FLAC is naturally; MP3 needs encoder delay/padding info written).
3. **Album-level loudness.** Measure the whole show and apply one gain to reach a target (e.g. -14
   or -16 LUFS), so quiet songs stay quiet relative to loud ones. Optional true-peak ceiling.
   Per-song normalization stays available but is not the default for albums.
4. **Album view.** One screen listing tracks with title, start, length, loudness and peak, flags
   for clipping or very short/long tracks, and a one-click export with the chosen preset.
5. **Tests:** tag round-trip, gapless joins for FLAC/MP3, album gain preserves relative levels.

Size: about 3–4 days.

## Phase 2: Operations layer and CLI

**Status:** done. `kerf_core::ops` has every capability as a typed, JSON-convertible request and
response (with a `Session` holding one project and its undo history), and `kerf-cli` offers `info`,
`analyze`, `detect`, `split`, `export` and `run` (any operation as JSON). The CLI binary is named
`kerf-cli` because `kerf` is the GUI; on Windows the GUI binary has no console, so the two stay
separate. Not yet done: "find silences" (planned for the MCP inspect tools) and moving the GUI's
own edits onto `ops`.

The foundation for both the CLI and MCP.

1. **Operations layer in `kerf-core` (`ops`).** Every capability as a typed request and response
   that converts to and from JSON: open/import/save, inspect, analyse range, detect songs, edit
   operations, markers, export (with dry run), undo/redo. One implementation, used by the CLI, the
   MCP server and eventually the GUI.
2. **`kerf` CLI** (a separate binary in the workspace). Subcommands mapping onto operations, with
   human-readable output by default and `--json` for scripts and agents. Example:
   `kerf split show.wav --songs 14 --setlist list.txt --preset cd --cue --out album/`.
   Batch over many files; non-zero exit codes on failure; never overwrites without `--force`.
3. **Tests:** each operation through the JSON layer; CLI end-to-end on generated audio.

Size: about 2–3 days.

## Phase 3: MCP server (headless)

**Status:** done. `kerf-mcp` (stdio, `rmcp` 3.11) serves one tool per `ops` request, generated
from its JSON Schema; `waveform` (PNG) and `find_silences` were added to `ops` (and the CLI).
Resources, the `prepare_live_album` prompt, progress and cancellation, and an `--allow` folder
sandbox are in. Compare and the null test came with Phase 5 (`compare` against history states
or files); named checkpoints wait for A/B. Audio content is not
sent to the model.

Lets any MCP client (Claude Desktop, Claude Code, IDEs) drive Kerf with no shell access.

The core insight: an LLM **cannot hear**, works **step by step**, and needs **typed, discoverable
operations**. So the server must report audio richly, keep a live session, and describe its tools
precisely.

- **Transport:** stdio first (local, simplest), using the official Rust MCP SDK (`rmcp`). Verify
  its current API and version before starting.
- **Session:** one live project per server, with undo history and the shared disk cache.
- **Tools** (all undoable, each returning a short summary of what changed):
  - Session: open, new, import audio, save, undo, redo, history.
  - Inspect: project summary (tracks, clips, markers, length, format); analyse a range (peak, RMS,
    LUFS, clipping); detect song starts (with per-candidate confidence); find silences;
    **render a waveform image of a range** (PNG returned as an image), which is the model's "eyes".
  - Edit: split, delete/ripple delete, cut/paste, fades, gain, normalize, crossfade settings;
    markers (add, move, rename, remove, apply detected).
  - Album (after Phase 1): set metadata, album loudness, album summary.
  - Export: every kind and preset, with a **dry run** reporting file names, timings and sector
    boundary errors before writing.
  - Compare: checkpoint and compare versions (loudness difference, null test).
- **Resources:** project summary, marker list, edit history.
- **Prompts:** guided workflows, starting with "prepare a live album" (detect, check, name, level,
  tag, export).
- **Safety:** everything non-destructive and undoable; exports never overwrite without an explicit
  flag; dry runs encouraged by tool descriptions; file access limited to paths the user provides.
- **Audio output to the model:** MCP can carry audio content, but whether a given model can listen
  to it varies. Text analysis and waveform images are the dependable path; audio is optional.
- **Tests:** tool schemas; scripted MCP sessions on generated audio, including undo and dry runs.

Size: about 3 days, given Phase 2.

## Phase 4: MCP inside the running app

**Status:** done. The app hosts the MCP server (opt-in in Preferences) on `127.0.0.1` behind a
token in a user-only connection file; `kerf-mcp --app` bridges a client's stdio to it. Operations
run on project snapshots off the UI thread and commit as one "AI: …" undo step only if the user
hasn't edited meanwhile (else they are redone), and never during a drag. Status-bar indicator with
Disconnect. `open`/`new` are not offered in the app. Remote connections (open decision 4) are not
supported.

The standout version: the assistant edits the project you have open, and **you watch the changes
happen on the timeline**, with every step in normal undo. You can stop it, adjust, or take over.

- The app hosts the same MCP tools on a local socket. Requests are queued into the UI loop and
  applied there, so the GUI and the assistant never edit concurrently.
- Each AI edit is labelled in the undo history (e.g. "AI: split at 3:12").
- A visible indicator while an assistant is connected, and a one-click disconnect.
- Opt-in in Preferences; off by default.

Size: about 2–3 days, given Phase 3.

## Phase 5: A/B alternatives and null test

**Status:** null test done: `kerf_core::compare` streams two versions (the project now, any
undo-history state, an audio file or a saved project) and reports bit-identity, peak/RMS of the
difference, null depth, per-channel figures and every differing region to the sample, with optional
alignment (FFT cross-correlation of the openings, whole-sample shifts up to a set maximum) and an
ignore-below threshold. It is the `compare` operation (CLI `kerf-cli compare`, exiting like `cmp`;
MCP tool, including in the app, where it can read the open project's history) and the app's
Compare window (History panel context menu, *File → Compare with File…*). A/B alternatives are
next.

- **A/B alternatives:** mark the current state as A, try a different crossfade, cut or level as B,
  and flip between them **during playback** with one key, staying in sync. Built on project
  snapshots (already cheap). Keep or discard either side.
- **Null test / compare:** compare two files, renders or project versions sample by sample: where
  they differ, by how much (peak and RMS of the difference), with optional automatic alignment.
  Proves edits are lossless and catches accidental changes. Exposed in the app, CLI and MCP.

Size: about 2–3 days.

## Phase 6: Remaining everyday features

**Status:** done.

From the comparison with established editors:

- ~~Scrubbing and J/K/L shuttle~~ (done: drag the playhead or Ctrl+drag the ruler; J/K/L up to
  8× either way, K+J/L for half speed; loop moved to Shift+L).
- ~~Undo history panel~~ (done: *View → History panel* or Ctrl+Shift+H; click any step to go
  back or forward to it, undone steps stay listed until the next edit, the saved state is marked).
- ~~Statistics and loudness panel~~ (done: *View → Statistics panel* or Ctrl+Shift+I; peak, true
  peak, RMS, integrated/max momentary/max short-term loudness, loudness range and clipping of the
  selection or project, measured in the background; live momentary, short-term and integrated
  loudness while playing. True peak and loudness range are also in `analyze` for the CLI and MCP).
- ~~Recent files~~ (done: *File → Open Recent* and Ctrl+Shift+O).
- ~~Customisable shortcuts~~ (done: *Edit → Keyboard Shortcuts…*; press keys to add one, a key
  already in use moves to the new command, reset one command or all; menus and tooltips show the
  keys as bound).

Size: about 3–4 days in total.

## Export improvements

From reviewing export against established editors.

- ~~File-name templates~~ (done: `{nn} - {title}` by default; fields {nn} {num} {title} {artist}
  {album} {year} {genre} {project}, `/` for folders; previewed in the dialog, clashes refused; also
  `--names` in the CLI and `names` for MCP). The app also asks before replacing files and remembers
  the export format and names.
- Leave stretches out of a split (pre-show, chatter between songs): a tick-box per track in the
  export dialog first; start/end regions later.
- Lossy formats (MP3/Opus/AAC), pending open decision 3. AIFF.
- ~~Dither options~~ (done: none / TPDF / TPDF with light or strong (F-weighted) noise shaping for
  16-bit, light by default for Audio CD; silence and audio already exact at the target depth are
  left undithered, so unedited 16-bit audio exports bit-identical; `--dither` in the CLI).
- Smaller: stems that follow the selection; CUE pregaps (`INDEX 00`).

## Phase 7: Platform, packaging and open-source readiness

- ~~**CI on Windows, macOS and Linux**~~ (done: fmt, clippy and cargo-deny on Linux; tests on Linux,
  Windows and macOS for every push to `main` and pull request. Actions pinned to SHAs, cache
  written only by `main`, job timeouts, Dependabot with a 7-day cooldown; the repository allows
  only GitHub's actions and `Swatinem/rust-cache`, SHA-pinned).
- ~~**Packages**~~ (done: the release workflow also builds a Linux AppImage (with pinned,
  checksummed appimagetool and runtime; `kerf-cli`/`kerf-mcp` reachable through it), a macOS
  .dmg per architecture with an ad-hoc signed `Kerf.app`, and a per-user Inno Setup installer
  for Windows. An app icon (`packaging/icons`, SVG source) is in the window, `kerf.exe` and
  every package; `.kerf` projects open from the file manager on Windows, and on Linux once the
  AppImage is integrated). Still to do:
  - *macOS:* opening `.kerf` from Finder. winit doesn't forward the open-document event, so it
    needs our own `NSApplicationDelegate` installed before launch finishes; until then the
    bundle declares no document types.
  - *Linux:* Flatpak on Flathub (the desktop entry, MIME type and AppStream metadata in
    `packaging/linux` are ready for it); a universal macOS build instead of two .dmg files.
- ~~**Release workflow**~~ (done: a pushed `v*` tag checks the tag against `Cargo.toml`, builds
  Linux x86_64 (on Ubuntu 22.04 for an older glibc), macOS arm64 and x86_64 and Windows x86_64
  from the tagged source with no cache, waits for approval in the `release` environment, and
  publishes archives of `kerf`, `kerf-cli` and `kerf-mcp` with `SHA256SUMS` and build-provenance
  attestations. Running it by hand is a dry run that builds without publishing).
- **Code signing** (see open decision 6):
  - *Windows:* a signature names the publisher, but no longer clears SmartScreen at once: OV and
    EV certificates alike build reputation per file as people download it. Keys must live in
    hardware or a cloud HSM, and certificates last at most 460 days (since March 2026). Plan:
    ship the first release unsigned (with a README note on the SmartScreen warning), then apply
    to the **SignPath Foundation** (free for open source, signs from GitHub Actions; the publisher
    shown is "SignPath Foundation"). For Kerf's own name instead: Certum's Open Source Code
    Signing (about €69/year, cloud key, shows "Open Source Developer, <name>"). Azure Artifact
    Signing ($9.99/month) takes individuals only in the USA and Canada for now.
  - *macOS:* notarisation needs an Apple Developer account ($99/year); without it Gatekeeper
    blocks the app unless the user overrides it. No free route.
- ~~**Licence**~~ (done: MIT OR Apache-2.0, with `LICENSE-MIT` and `LICENSE-APACHE`).
- ~~**Dependency licence checks**~~ (done: `cargo-deny` in CI, `deny.toml`; revisit the allowed
  licences once Kerf's own licence is chosen).
- **AAC decoding as a build option,** since AAC may involve patent licensing in some countries
  (MP3's patents have expired).
- ~~Contributor docs~~ (done: `CONTRIBUTING.md` with how the code is organised, `SECURITY.md`).
- ~~**Going public**~~ (done 2026-11-24: public, with private vulnerability reporting, Dependabot
  alerts and security updates, secret scanning with push protection, approval for outside
  contributors' workflows, and a ruleset blocking force-pushes to and deletion of `main`).

## Phase 8: Song detection on real broadcasts, and MCP polish

From the first real test through `kerf-mcp`: an assistant splitting a 53-minute radio broadcast of
a festival concert (8 songs, Swedish host voice-overs, professionally mixed and broadcast-limited).
Kerf's own tools weren't enough to find the songs. With the setlist, `detect_songs` returned 14
starts: 5 correct, 2 songs missed, 7 false starts. Its loudness-gap cues barely exist after
broadcast compression (loudness range 2.7 LU), and waveform images can't tell a voice-over from
the band. The songs were only placed reliably after running an outside transcription (Whisper)
and matching lyrics and speech by hand.

**Finding the songs**, in order of payoff:

1. ~~**`spectrogram` tool**~~ (done: op, CLI `kerf-cli spectrogram` and MCP, with
   `run --images DIR` for images from any step; mono mix, log or linear frequency up to 16 kHz by
   default, 80 dB below the loudest point, markers, time grid and 100 Hz / 1 kHz / 10 kHz lines
   with their rows reported. A view in the app is still to do, with the spectral view under
   *Later*.)
2. ~~**Speech and voice-over detection**~~ (done: `find_speech` (op, CLI `run`, MCP): talk
   from the depth of the voice band's dips between syllables and the flatness at its peaks,
   tuned on the festival broadcast against a transcript. It finds presenters over crowd noise
   and over a band's intro and the singer talking between songs, and flags 0.2% of the music;
   it misses talk under a loud cheering crowd. Telling a presenter over a song from singing is
   left to transcription.)
3. **Optional transcription**, found and enabled like FFmpeg (a whisper.cpp binary or model file;
   off when absent): a `transcribe` op returning timed segments, and **lyric-aware song
   detection**: match setlist titles against sung hook lines ("head games", "urgent") to place
   and name songs, and use the band's spoken introductions ("this one's called…"). This is what
   made the test recording solvable. Ties in with offline transcription under *Later* and open
   decision 5.
4. ~~**Tune `detect_songs` on broadcast material.**~~ (done: on both test broadcasts the
   loudness and noise cues fired through most of the music (compressed, distorted guitars).
   Added missing bass with unsteady harmonics, and talk, as gap cues, and the old cues count for
   less when they fire most of the time. Talk leading into a song stays with it; talk at the
   start or end becomes an *Intro*/*Outro* marker. Festival broadcast: all 8 starts plus the
   intro, with 4 extra lower-confidence starts (was 5 of 8 and 7 extra). A second broadcast,
   not used for tuning: the intro and all 7 songs, nothing extra (was 3). Still open: a crowd
   singalong inside a song looks like a gap; markers can land a few seconds into talk drowned
   by cheering. Regression tests run detection on the measurements of three broadcasts, saved
   in `kerf-core/tests/fixtures` by `examples/detect_features.rs`: it must find what it finds
   today, and no fewer of the hand-placed song starts.)
5. **Voice-over handling in the album workflow:** list detected voice-overs in the Album window
   and `album_summary`, with one-click "cut between songs" (over crowd noise) or "trim with fade"
   (over music at a show's start or end).

**MCP polish:** done.

- ~~**Smaller `tools/list`**~~ (done: each tool carries only the `$defs` it refers to; the list
  went from about 134 KB to 34 KB, which every client loads into the model's context).
- ~~**`prepare_live_album`'s `recording` argument**~~ (done: optional; left out, the assistant
  asks, or in the app works on the open project; all arguments are in the README).
- ~~**Claude Code setup in the README**~~ (done: `claude mcp add` and `.mcp.json`).
- ~~**Markers in one call**~~ (done: `set_markers` takes a list of markers (position, name,
  optional artist and ISRC) and replaces or adds them as one undo step; CLI `run` too).

**Agents with a shell (CLI and skill):** done. MCP loads every tool's schema into the model's
context; an agent that can run commands can use `kerf-cli` with a skill instead, at almost no
context cost and alongside other tools.

- ~~Undo history saved in projects~~ (done: the last 100 steps and anything redoable; audio only
  the history uses is saved too; if that audio is missing the project opens without its history.
  The app, `kerf-cli` and the MCP server all keep it).
- ~~`kerf-cli run --save [PROJECT]`~~ (done: saves after the steps, also after a failure, so the
  file always matches what was done).
- ~~Refuse to overwrite a project changed since it was opened~~ (done: `save` fails with
  `modified` unless `force`; compared by content, since file times are coarse on some file
  systems. The app checks too: saving over a project changed on disk asks whether to replace it
  or open it again, and an assistant saving through the app is held to the same check).
- ~~`kerf-cli ops [NAME]`~~ (done: operations and parameters generated from the same schema as
  the MCP tools, which now share that code).
- ~~A skill~~ (done: `skills/kerf/SKILL.md`, the step-by-step workflow and the live-album steps,
  built into `kerf-cli`: `kerf-cli skill install` writes it for Claude Code with the command
  that runs `kerf-cli` on that computer (on the PATH, through the AppImage, or by full path in
  Kerf.app or the Windows install folder), so every package carries it).
- ~~Markers addressed by name or number~~ (done: `update_marker` and `remove_marker` take
  `number` (1 for the first in time) or `marker_name` as well as `id`; a name shared by two
  markers is refused rather than guessed).

Size: spectrogram about 1 day; speech detection 2–3 days; transcription and lyric matching 3–5
days, pending open decision 5.

## Later and ambitious

- **Offline speech transcription** with a local model (nothing sent to the cloud): name songs from
  the band's own introductions ("this one's called…"), and edit speech by editing its transcript
  for podcasts and interviews. Large, but the most striking differentiator.
- **Read uncompressed WAV directly** (no cache copy) when it already matches the project format:
  halves disk use and makes import instant for large WAV collections.
- **Regions** (start/end, not just point markers) for precise gaps between CD tracks.
- **Recording**, if Kerf should ever capture audio rather than only edit it.
- **Spectral view and spectral selection.**

## Known limitations

- Song detection is tuned on synthetic audio; defaults need real concert recordings to refine.
  On broadcast-compressed radio recordings it can find a few extra starts (a crowd singalong,
  a presenter over the music); check them with `spectrogram` and `find_speech`.
  Songs that flow into each other (segues) need markers by hand.
- Exports at sample rates that aren't a multiple of 75 Hz (e.g. 32 kHz) can't be made CD-safe.
- Playback has only been verified by tests, not on a range of real audio devices.
- Big-endian processors are not supported (no current desktop platform uses one).

## Open decisions

1. ~~Licence choice~~ (decided: MIT OR Apache-2.0).
2. Album loudness default target (-14 LUFS streaming vs. -16 or lower for dynamic live music).
3. Lossy export: MP3 via LAME (LGPL) and/or Opus; also AAC, DDP for CD replication.
4. Whether the in-app MCP server should also accept connections from other machines (default:
   local only).
5. Transcription model and its size/licence, if pursued.
6. Code signing: SignPath Foundation (free, publisher "SignPath Foundation") or Certum Open Source
   (about €69/year, your name) for Windows; whether to pay for Apple notarisation on macOS.

## Suggested order

Phase 1 → Phase 2 → Phase 3 → Phase 4, with Phase 7's CI added early (it protects everything
after it). Phases 5 and 6 can be interleaved as smaller tasks. In Phase 8, the spectrogram tool comes
first (small, immediately useful to assistants), then speech detection, then transcription once
open decision 5 is settled.
