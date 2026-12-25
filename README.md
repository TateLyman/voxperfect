# ONDA

A dancer for FL Studio. She is made of glass, chrome, ink, jelly or pearl, she stands on your
real FL Studio window, and your playlist shows through her. Kicks and 808s send waves across the
interface from under her feet. She makes no sound and changes none.

The same dancer has two more sets: **Studio**, a paper backdrop with your project title and tempo
as giant lettering, and **Cinema**, your live project as a wall of light over black water with a
camera that cuts on the bar. All three can be recorded to MP4, with sound, in 16:9, 9:16 and 1:1.

## Install

ONDA is a VST3 for 64-bit Windows 10 and 11. It needs a graphics card with Direct3D 12.

1. Copy `ONDA.vst3` to `C:\Program Files\Common Files\VST3`.
2. In FL Studio: Options, Manage plugins, Find installed plugins.
3. Put ONDA in the last slot of the master track and press **Stand on FL Studio**.

Hold **Alt** over her to drag her; the wheel changes her size. Everything else clicks through.

To record her with OBS, use Display Capture. Window Capture leaves out transparent windows.

## What has been tested

Every push builds the plugin on Windows and runs it in `onda-host`, a stand-in for the DAW, and in
pluginval at strictness 8. Those machines have no graphics card, so speed on real hardware, and
FL Studio itself, still have to be tried by hand.

## Keys

Add **ONDA Keys** as an instrument to direct her from the piano roll. Note names are FL Studio's.

| Keys | What happens |
| --- | --- |
| C2, C#2, D2, D#2, E2 | Clear, Mercury, Ink, Jelly, Pearl |
| F2 | She comes apart into dust and back |
| F#2 | One big wave |
| C3 and up | One step per key, while the key is held |

The controls in the window are also 25 automatable parameters.

## If something goes wrong

`%APPDATA%\ONDA\log.txt` says which graphics card is in use and what failed.

## Build

```
cargo build --release -p onda-plugin      # target/release/onda.dll is the plugin; rename it ONDA.vst3
cargo test -p onda-core -p onda-plugin
```

| Part | What it is |
| --- | --- |
| `crates/onda-core` | Dancer, listening, choreography, renderer, controls. No platform code. |
| `crates/onda-plugin` | VST3, windows, overlay, live capture, recorder. |
| `crates/onda-host` | A small VST3 host that drives the plugin like a user would and takes screenshots. |
| `crates/onda-film` | Renders stills and the demo film offline. |
| `crates/onda-web`, `web` | The live demo page (WebAssembly, WebGL 2). |
| `tools/sculpt` | Builds the dancer and her 66 steps in `assets`. |

Third-party material is listed in [NOTICE.md](NOTICE.md).
