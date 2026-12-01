# Puppeteer RS

![Puppeteer RS](assets/icons/puppeteer-logo.png)

A 3D character animation app written in Rust, in the spirit of studio animation tools:

- Build characters from simple body parts on a skeleton rig.
- Pose them with rotation rings and IK.
- Set keyframes and shape the motion in a graph editor and dope sheet.
- Let an AI Copilot pose and animate from words, pictures or your voice.

Puppeteer RS is an original application. It shares ideas and workflow with professional animation software, not
code, names or assets.

## Documentation

- **[User guide](docs/user/README.md):** getting started, features, keyboard and mouse, the AI Copilot, export and
  playblast, and troubleshooting.
- **[Developer docs](docs/dev/README.md):** architecture, data formats, building and testing, extending, and the AI
  integration.
- **[Roadmap](docs/ROADMAP.md):** the 10 enhancements behind the current feature set.

## Run

```
cargo run --release
```

Open a scene directly: `puppeteer scene.pup`. Demo flags: `--frame 20 --select Pip/LowerArm.R --graph`. All the
flags are listed in [Export and playblast](docs/user/export-and-playblast.md#command-line-options).

## Features

- **Characters and rigs:**
  - A character is a tree of bones. Every bone can carry a box, ball, cylinder, capsule or cone.
  - Ready-made characters: Pip (a biped), a robot, a dog, a bird, a snake, a desk lamp and a ball.
  - Animated starters: Pip waving and a bouncing ball.
  - A symmetry mode edits `.L` / `.R` bones together.
- **Posing:**
  - Rotation rings, with Ctrl for 5° steps.
  - Two-bone IK for arms and legs, and pins that keep feet planted.
  - Joint limits that the rings, IK and AI all respect.
- **Animation:**
  - Keys per bone or per character, and auto key.
  - A timeline and a graph editor with Smooth, Linear and Step keys.
  - A dope sheet with box select, retime, scale timing, loop, hold, pose copy/paste and left/right mirror.
  - Onion skins and motion trails.
- **Libraries and safety:**
  - Character, pose and clip libraries.
  - Autosave with crash recovery.
  - Named versions with thumbnails, kept in the scene file.
  - Undo for everything.
- **AI Copilot:**
  - Works with local Ollama models or cloud models through OpenRouter.
  - Streams commands that apply as they arrive; one answer is one undo step.
  - Pictures, and a "Pictures to poses" pose table.
  - Checks and fixes its own animations.
  - Sends quick edits to a fast model.
  - Shows cost estimates and keeps a monthly budget.
- **Voice:** push-to-talk and hands-free control with Windows' offline speech, including commands that need no
  model ("play", "go to frame 12", "key it").
- **MCP server:** Claude Code, Claude Desktop, Cursor and other agents can read, animate, check, render and
  playblast in the running app. It is local only and off by default.
- **Output:**
  - `.pup` scene files (JSON, saved atomically).
  - OBJ of the current pose.
  - glTF 2.0 (`.glb`) with skeletons and animation.
  - Playblasts and turntables as GIF or PNG frames.

## Controls

| Action | Input |
|---|---|
| Select a bone | Left click its body part (or the Outliner) |
| Rotate | Drag a ring (Ctrl: 5° steps) |
| Reach with a limb (IK) | Drag the purple square on a hand or foot |
| Orbit / pan / zoom | Right drag / Shift+Right or Middle drag / wheel |
| Play / pause | Space |
| Previous / next frame, first / last | Left / Right, Home / End |
| Key bone / key character | K / Shift+K |
| Graph editor / dope sheet | G / D |
| Onion skins / trail / library | O / T / B |
| AI Copilot | Ctrl+L |
| Undo / redo | Ctrl+Z / Ctrl+Y |

The full list is in [Keyboard and mouse](docs/user/keyboard-and-mouse.md).

## Layout

```
src/
  main.rs        window setup
  app.rs         UI: viewport, outliner, inspector, timeline, graph editor, shortcuts
  app/           feature windows: copilot_ui, dopesheet, onion, history, library_ui,
                 refpose_ui, playblast, mcp_ui, voice_ui
  rig.rs         scene, characters, bones, channels, forward kinematics, limits
  anim.rs        animation curves (Smooth / Linear / Step, cycles)
  ik.rs          two-bone IK
  prims.rs       body-part meshes;  mesh.rs  triangle meshes
  templates.rs   ready-made characters and starter animations
  io.rs          .pup files, versions, OBJ export;  gltf.rs  glTF export
  copilot.rs     AI command language;  llm.rs  model worker;  openrouter.rs  cloud models
  checks.rs      animation checks, routing, costs;  refpose.rs  pictures-to-poses table
  library.rs     character / pose / clip libraries
  mcp.rs         MCP server;  voice.rs  Windows speech
  settings.rs    app settings;  render.rs  OpenGL renderer;  camera.rs  orbit camera
tools/make_icons.py   generates the logo and icons in assets/icons
```

## Build notes

Rust 1.80+ on Windows (OpenGL 3.3). On machines with little memory, build with `cargo build -j 1` and
`CARGO_INCREMENTAL=0`. `cargo test` runs the unit tests. Live model tests are ignored by default; see
[Building and testing](docs/dev/building-and-testing.md).
