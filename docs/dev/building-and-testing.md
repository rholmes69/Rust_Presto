# Building and testing

## Toolchain

- Rust 1.80 or newer (edition 2021), on Windows. The voice feature uses Windows' System.Speech through PowerShell;
  everything else is portable Rust but has only been run on Windows.
- An OpenGL 3.3 driver.
- `build.rs` embeds `assets/icons/puppeteer.ico` into the exe with `winresource` (Windows only). The window icon is
  `assets/icons/puppeteer-256.png`. `tools/make_icons.py` regenerates the icons.

Dependencies (see `Cargo.toml`): eframe 0.31 (glow), glam, serde and serde_json, rfd (file dialogs), image (png,
jpeg, gif), dirs, ureq 3 (HTTP), base64, and tiny_http (the MCP server and the mock servers in tests).

The dev profile is `opt-level = 1` for this crate and `opt-level = 3` for dependencies, so debug builds still
animate smoothly. Don't change profile settings casually: doing so rebuilds every dependency.

## Build

```
cargo build --release          # target/release/puppeteer.exe
cargo run --release -- scene.pup
```

On machines with little free memory or disk:

```
set CARGO_INCREMENTAL=0
cargo build -j 1
```

A single job keeps peak RAM low. Turning off the incremental cache saves several hundred MB of disk. Stop any local
Ollama model (`ollama stop <model>`) before building on a small machine. The first release build compiles every
dependency with full optimisation and can take 10+ minutes on a slow machine.

## Unit tests

```
cargo test -j 1
```

About 45 tests run in under a second. They cover:

- **Model:** curves (interpolation, no overshoot, cycles), forward kinematics, IK reach and limits, mirror pairs, key
  retiming and scaling, and the templates.
- **Files:** `.pup` round trips, atomic saves, versions, OBJ, and the glTF structure (`gltf.rs`).
- **Copilot:** the schema, the stream parser, lenient parsing, every action, instant commands, routing and cost
  helpers, and checks.
- **OpenRouter:** a mock server built with tiny_http (`TR_OPENROUTER_URL` points the client at it).
- **MCP:** the protocol (initialize, tools/list, tool errors, unknown methods), Origin checks, and a real HTTP round
  trip (202, 403 and 405).
- **Voice:** mis-hearing fixes, number conversion, transport phrases, the helper's line protocol, and speakable
  text.
- **Pictures to poses:** pose-table parsing, applying it, and the picture planes.
- **Playblast:** GIF encoding and cropping.

## Live tests (ignored by default)

These call real models or write files, so they only run on request:

```
set PR_TEST_MODEL=openrouter:anthropic/claude-haiku-4.5
set PR_TEST_PROMPT=Make Pip wave hello with his right hand for 2 seconds
cargo test live_copilot_animates -- --ignored --nocapture
```

- `PR_TEST_MODEL` (required): a local Ollama model name, or `openrouter:<id>` for a cloud model.
- `PR_TEST_PROMPT` (optional): the request. The default is the wave above.
- `PR_TEST_SAVE` (optional): a path to save the resulting scene as `.pup`.
- Cloud models need a key in the settings file, or in `OPENROUTER_API_KEY`. A cloud run costs real money, so
  prefer a cheap model.

`dump_characters` (`src/templates.rs`, ignored) writes every template to the `.pup` path in `PR_DUMP`, which is
useful for checking templates in the app.

## Seeing changes in the running app

Start-up flags put the app in a known state for screenshots and manual checks:

```
puppeteer.exe demo.pup --frame 20 --select Pip/LowerArm.R --graph
puppeteer.exe --dope --onion --trail
puppeteer.exe --copilot "make Pip nod twice" --copilot-model openrouter:anthropic/claude-haiku-4.5
puppeteer.exe --pictures front.png,side.png
puppeteer.exe demo.pup --playblast out.gif --turntable
puppeteer.exe --mcp
```

With `--mcp`, a small Python or curl client can drive the app over `http://127.0.0.1:47811/mcp` (JSON-RPC:
`initialize`, `tools/list`, `tools/call`). This is the quickest end-to-end check of the command language.
