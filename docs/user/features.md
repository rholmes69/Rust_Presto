# Features

Units are centimetres, Z is up, the floor is at height 0, and characters face the front view. A character's left
is its own left (+X).

## Characters and rigs

A character is a tree of **bones**. Each bone can carry one **body part**: a box, ball, cylinder, capsule or cone,
with its own size, offset, turn and colour.

- **Add** menu, ready-made characters:
  - Pip (biped): 21 bones with arms, legs, head and eyes.
  - Desk lamp.
  - Ball, with squash and stretch.
  - Dog (quadruped).
  - Bird.
  - Robot (biped): uses Pip's skeleton, so Pip's poses and clips fit it.
  - Snake.
- **Add** menu, animated characters: **Pip, waving** and **Bouncing ball**.
- **Add > Child bone of selection** adds a bone under the selected one.
- **Inspector** bone tools:
  - Rename the bone and edit its joint position.
  - Turn **Visible shape** on or off, and edit the part's shape, size, offset, turn and colour.
  - **Add child bone**, **Delete bone**, and **Delete character** (on the root bone).
- **Symmetry (.L / .R edits go to both sides):** with this on, editing a bone whose name ends in `.L` or `.R` also
  edits its mirror twin.

## Posing

- **Select:** click a body part in the viewport, or a bone in the Outliner. **Esc** clears the selection.
- **Rotate:** drag the red, green or blue ring to turn the bone about X, Y or Z. Hold **Ctrl** for 5° steps.
- **Move the character:** drag the root bone's body to slide the whole character along the floor.
- **Exact values:** the Inspector shows Move, Rotate and Scale for X, Y and Z.
- **Reset pose** puts the selected bone back to its rest pose.

### IK, pins and joint limits

- **Reach with a limb (IK):** select a hand or foot and drag its purple square. The shoulder and elbow (or hip and
  knee) turn so the limb reaches the spot.
- **Pin here:** keeps a hand or foot on its spot while the body moves, for example feet on the floor while the hips
  crouch. **Unpin** lets it move with the body again.
- **Joint limits:** tick **Joint limits** in the Inspector to set a minimum and maximum for each rotation. The rings
  and IK stay inside the range. Pip comes with sensible limits; knees, for example, bend one way only.

## Keyframes and the timeline

- **K** keys the selected bone; **Shift+K** keys the whole character.
- **Delete** removes the selected bone's keys on the current frame. If keys are selected in the dope sheet, it
  deletes those instead.
- Each channel in the Inspector has its own key button: it sets a key on this frame, or removes the one that's
  there.
- **Auto key (record every change)** turns every pose change into a key.
- **Timeline:**
  - **|<**, **<**, **Play/Pause**, **>** and **>|** buttons.
  - **Frame:** the current frame.
  - **Range:** the start and end frames.
  - Frame rate: 12, 24, 25, 30 or 60 fps.
  - Click or drag the ruler to scrub. Yellow marks are keys.

## Graph editor (G)

Shows the animation curves of the selected bone.

- Drag a key to change its frame and value.
- Pick **Smooth**, **Linear** or **Step** for the selected key, or **Delete key**.
  - **Smooth:** a spline that never overshoots past the keys.
  - **Linear:** straight lines between keys.
  - **Step:** holds the value until the next key. Use it for blocking.

## Dope sheet (D)

One row of key diamonds for each animated bone of the selected character, plus a summary row.

- **Select:** click a key, Shift+click to add more, or drag a box.
- **Retime:** drag the selected keys left or right.
- **Scale timing:** type a factor (for example x2 or x0.5), then **Scale timing** stretches or squeezes the selected
  keys around the first one.
- **Delete keys** removes the selection.
- **Pose tools:**
  - **Copy pose** (Ctrl+C) and **Paste pose** (Ctrl+V) copy and paste a pose.
  - **Mirror pose** (M) swaps left and right.
  - **Hold** (H) repeats the selected bone's previous key on this frame.
- **Loop:** repeats the keyed section before and after it, for walk cycles and idles. It applies to the selected
  bone, or to the whole character when no bone is selected.

## Onion skins and motion trail

- **Onion** (O) shows see-through ghosts of earlier frames (blue) and later frames (red).
  - **-** sets how many ghosts come before, and **+** how many come after.
  - **every** sets the number of frames between ghosts.
- **Trail** (T) draws the path of the selected joint over the frame range, with a dot on each key. Click a dot to
  jump to that key.

## Check animation

**Edit > Check animation** lists:

- Keys past joint limits.
- Body parts sinking through the floor.
- Loops whose first and last keys differ, so they jump.
- Keys outside the frame range.

The result shows in the status bar. The Copilot runs the same checks on its own answers (see
[AI Copilot](ai-copilot.md)).

## Library (B)

**File > Library...** keeps characters, poses and animation clips for reuse in any scene. They are stored in your
user settings folder (`%APPDATA%\puppeteer\library`), not in the scene.

- **Characters:** save the selected character's rig and body parts, then **Add** it to another scene.
- **Poses:** save the current pose (with a thumbnail), then **Apply** it to the selected character. Bones are matched
  by name. With Auto key on, it also keys the pose.
- **Clips:** save the selected character's animation, then **Apply here** to put it on any character with the same
  bone names, starting on the current frame.
- **x** removes an item from the library.

## Autosave, recovery and versions

- **Autosave:** while there are unsaved changes, the app saves a recovery copy every 45 seconds. A clean save or exit
  removes it. After a crash, the app offers to recover it the next time it starts.
- **File > Versions...:** **Save version** stores a named snapshot, with a thumbnail of the viewport, inside the
  `.pup` file. **Restore** brings a version back (Ctrl+Z undoes the restore), and **Delete** removes one.

## Undo

Every edit can be undone with Ctrl+Z and redone with Ctrl+Y, including a whole Copilot answer, which counts as one
step.

## View

- **View** menu:
  - Front, Side, Top and Perspective cameras.
  - **Frame everything** (F).
  - **Show all skeletons**.
  - **Orthographic**.
  - Graph editor and dope sheet switches.
- Orbit, pan and zoom with the mouse: see [Keyboard and mouse](keyboard-and-mouse.md).
