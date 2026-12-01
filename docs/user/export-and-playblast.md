# Export and playblast

## Scene files (.pup)

- **File > Save** (Ctrl+S) and **Save As...** (Ctrl+Shift+S) write a `.pup` file. A `.pup` file is plain JSON holding
  the characters, their keys, the frame range and any saved versions.
- Saving writes a temporary file first and then swaps it in, so a crash mid-save can't damage the old file.
- **File > Open...** (Ctrl+O), dropping a `.pup` file on the window, or `puppeteer.exe scene.pup` opens a scene.

## OBJ: the current pose

**File > Export pose as OBJ...** writes the geometry of the current frame as a Wavefront OBJ. Blender and most other
3D tools can import it. It has no skeleton and no animation.

## glTF (.glb): characters, skeletons and animation

**File > Export glTF (.glb)...** writes a binary glTF 2.0 file of every visible character:

- One node per bone, with its body part as a coloured mesh.
- The animation, sampled once per frame across the frame range.
- Units converted to metres with Y up, as glTF expects.

The file opens in Blender (File > Import > glTF 2.0), game engines and web viewers.

## Playblast: GIF or PNG frames

**File > Playblast...** records the 3D view exactly as it looks. Frame the shot first.

- **Frame range:** records every frame from the start to the end of the range.
- **Turntable:** spins the camera once around the pose on the current frame. **frames per turn** can be 12 to 240.
- **Animated GIF** (one file) or **PNG sequence** (a folder of numbered frames).
- **max width (px):** 240–1920. Larger views are scaled down.
- Each frame shows the scene name and frame number.
- Press **Record...**, choose where to save, and wait. Floating windows hide while it records. **Esc** stops early.
  The GIF is written once all frames are captured.

From the command line: `puppeteer.exe scene.pup --playblast out.gif` starts recording the range as soon as the
window opens. The app stays open afterwards.
`--playblast some-folder` writes PNGs instead, and adding `--turntable` records a spin.

## Command-line options

| Option | Does |
|---|---|
| `scene.pup` | Open this scene |
| `--frame N` | Start on frame N |
| `--select Character/Bone` | Select a bone, e.g. `--select Pip/LowerArm.R` |
| `--graph`, `--dope`, `--onion`, `--trail` | Open the graph editor or dope sheet, or turn on onion skins or the motion trail |
| `--copilot "request"` | Send a request to the Copilot at start-up |
| `--copilot-model NAME` | Use this model for that run |
| `--pictures a.png,b.png` | Open Pictures to poses with these pictures |
| `--playblast out.gif` or `--playblast folder` | Record a playblast |
| `--turntable` | With `--playblast`: record a turntable |
| `--mcp` | Turn on the MCP server for this run |
