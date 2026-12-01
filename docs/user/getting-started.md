# Getting started

## Run the app

- **From a build:** run `puppeteer.exe` (in `target\release` after `cargo build --release`).
- **From the source:** `cargo run --release`.
- **Open a scene directly:** `puppeteer.exe my-scene.pup`, or drop a `.pup` file on the window.

The app needs Windows with OpenGL 3.3. The AI Copilot is optional: it needs either [Ollama](https://ollama.com)
running locally or an OpenRouter key (see [AI Copilot](ai-copilot.md)).

If the app closed without saving last time, it first asks **Recover unsaved work?** Choose **Recover it** to get back
the last autosave, or **Discard**.

## The window

```
+--------------------------------------------------------------------------+
| File  Edit  Add  View  Help  |  AI Copilot                               |
+-----------+-------------------------------------------+------------------+
| Outliner  |                                           |  AI Copilot      |
|           |              3D viewport                  |  (chat, models,  |
| Inspector |                                           |   pictures,      |
|           |                                           |   voice)         |
+-----------+-------------------------------------------+------------------+
| |< < Play > >|  Frame  Range  fps  Auto key  Key  Graph  Dope  Onion ...  |
| timeline ruler (yellow marks are keys)                                    |
+--------------------------------------------------------------------------+
```

- **Outliner:** the characters in the scene and their bones. Click a name to select it; **(o)** shows or hides a
  character.
- **Inspector:** the selected bone's channels (move, rotate, scale), joint limits, IK pin, body part shape, and bone
  tools.
- **3D viewport:** click a body part to select its bone, then drag the coloured rings to rotate it.
- **Timeline:** play controls, the current frame, the frame range, frames per second, keying, and the switches for
  the graph editor, dope sheet, onion skins and motion trail.
- **AI Copilot** (Ctrl+L, or the **AI Copilot** button in the menu bar): describe a pose or animation in words.

## Your first animation in 5 steps

1. **File > New starter scene**, or **Add > Pip (biped)** in an empty scene.
2. Go to frame 1 (**Home**). Click Pip's right upper arm, then drag the green ring to lower the arm to the side.
   Press **K** to key the bone.
3. Move to frame 12 (type 12 in **Frame**, or drag on the ruler). Drag the ring to raise the arm, and press **K**.
4. Go to frame 24 and lower the arm again, then press **K**. Set **Range** to 1 and 24.
5. Press **Space** to play. Open the **Graph editor** (G) to smooth the motion, then **File > Save** (Ctrl+S).

Or let the AI do it: open the Copilot and type "Make Pip wave hello with his right hand for 2 seconds".

Next: [Features](features.md) · [Keyboard and mouse](keyboard-and-mouse.md)
