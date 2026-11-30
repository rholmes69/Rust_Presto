# Puppeteer RS

![Puppeteer RS](assets/icons/puppeteer-logo.png)

A 3D character animation app written in Rust, in the spirit of studio animation tools: build characters from
simple body parts on a skeleton rig, pose them with rotation rings, set keyframes, and shape the motion in a
graph editor. Puppeteer RS is an original application; it shares ideas and workflow with professional animation
software, not code, names or assets.

## Run

```
cargo run --release
```

Open a scene directly: `puppeteer scene.pup`. Demo flags: `--frame 20 --select Pip/LowerArm.R --graph`.

## Features

- **Characters and rigs:** a character is a tree of bones; every bone can carry a body part (box, ball, cylinder,
  capsule or cone) with its own size, offset, turn and colour. Add child bones, delete bones, rename, and edit
  joint positions in the Inspector.
- **Ready-made characters** (Add menu): Pip, a 21-bone cartoon biped with eyes; a desk lamp; a ball. Animated
  versions: Pip waving, and a bouncing ball with squash and stretch. The starter scene shows both.
- **Posing:** click a body part to select its bone, then drag the red, green or blue ring to rotate it about X, Y or
  Z (hold Ctrl for 5° steps). Drag the root bone's body to slide the whole character along the floor. Exact values
  for move, rotate and scale are in the Inspector.
- **Keyframes:** K keys the selected bone, Shift+K the whole character, Delete removes the bone's keys on the current
  frame. Each channel has its own key button, and **Auto key** records every change.
- **Timeline:** play, pause, step, scrub, start/end range and frame rate (12–60 fps). Keys show as yellow marks.
- **Graph editor (G):** the curves of the selected bone; drag keys to change their time and value, and switch a key
  between Smooth (overshoot-free spline), Linear and Step.
- **Files:** scenes save as `.pup` (JSON, written atomically); File > Export pose as OBJ writes the current frame's
  geometry for other 3D tools. Undo/redo for every edit.

## Controls

| Action | Input |
|---|---|
| Select a bone | Left click its body part (or the Outliner) |
| Rotate | Drag a ring (Ctrl: 5° steps) |
| Orbit / pan / zoom | Right drag / Shift+Right or Middle drag / wheel |
| Play / pause | Space |
| Previous / next frame, first / last | Left / Right, Home / End |
| Key bone / key character | K / Shift+K |
| Graph editor | G |
| Undo / redo | Ctrl+Z / Ctrl+Y |

## Layout

```
src/
  main.rs        window setup
  app.rs         UI: viewport, outliner, inspector, timeline, graph editor
  rig.rs         scene, characters, bones, channels, forward kinematics
  anim.rs        animation curves (keys, Smooth / Linear / Step interpolation)
  prims.rs       body-part meshes (smooth normals, cached by size)
  templates.rs   ready-made characters and starter animations
  io.rs          .pup files and OBJ export
  render.rs      OpenGL renderer;  camera.rs  orbit camera;  mesh.rs  triangle meshes
tools/make_icons.py   generates the logo and icons in assets/icons
```

## Build notes

Rust 1.80+, Windows (OpenGL 3.3). On machines with little memory, build with `cargo build -j 1` and
`CARGO_INCREMENTAL=0`. `cargo test` runs the unit tests (curves, kinematics, rigs, meshes, files).
