# Data formats

All formats are JSON written with serde (`serde_json::to_string_pretty`). `glam::Vec3` serialises as `[x, y, z]`.

## Scene file (`.pup`)

Written by `io::save_with_versions` and read by `io::load_with_versions` (`src/io.rs`). Saving writes
`<name>.pup.tmp` first and then renames it over the target, so a crash mid-write leaves the old file intact.

```json
{
  "format": "puppeteer-scene",
  "version": 1,
  "scene": {
    "characters": [
      {
        "name": "Ball",
        "visible": true,
        "bones": [
          {
            "name": "Ball",
            "parent": null,
            "offset": [0.0, 0.0, 0.0],
            "part": {
              "shape": "Ball",
              "size": [20.0, 20.0, 20.0],
              "offset": [0.0, 0.0, 10.0],
              "rot": [0.0, 0.0, 0.0],
              "color": [0.9, 0.3, 0.2]
            },
            "pose": [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0],
            "curves": [
              { "keys": [] }, { "keys": [] },
              { "keys": [ { "frame": 1.0, "value": 60.0, "interp": "Auto" },
                          { "frame": 12.0, "value": 0.0, "interp": "Linear" } ], "cycle": true },
              { "keys": [] }, { "keys": [] }, { "keys": [] },
              { "keys": [] }, { "keys": [] }, { "keys": [] }
            ]
          }
        ]
      }
    ],
    "fps": 24.0,
    "start": 1,
    "end": 24
  },
  "versions": []
}
```

### Fields

- **`format`** must be `"puppeteer-scene"`. Otherwise loading fails with "not a Puppeteer RS scene". `version` is 1.
- **`Scene`** (`src/rig.rs`): `characters`, `fps`, `start`, `end`. The default scene is 24 fps, frames 1–72.
- **`Character`:** `name`, `bones`, and `visible` (default `true`).
- **`Bone`:**
  - `parent`: an index lower than the bone's own index, or `null` for the root.
  - `offset`: the rest joint position in the parent's frame (for the root: in the world).
  - `part`: optional.
  - `pose`: the current 9 channel values `tx ty tz rx ry rz sx sy sz` (cm, degrees, scale factors).
  - `curves`: always 9 `FCurve`s, one per channel, in that order. Missing curves default to 9 empty ones.
  - `limits`: optional `[[min, max] × 3]` in degrees for rx, ry and rz. Omitted when the joint is free.
  - `pin`: optional world position the IK keeps this limb end on. Omitted when not pinned.
- **`Part`:**
  - `shape`: `Box`, `Ball`, `Cylinder`, `Capsule` or `Cone`.
  - `size`: in cm.
  - `offset` and `rot`: the placement inside the bone frame (rot is Euler degrees, X then Y then Z).
  - `color`: linear 0–1 RGB.
- **`FCurve`** (`src/anim.rs`): `keys` sorted by frame. `cycle` repeats the keyed section and is omitted when false.
- **`Key`:** `frame`, `value`, and `interp`: `Auto` (shown as Smooth), `Linear` or `Step`. It describes how the
  curve leaves this key.
- **`versions`** (`io::Version`): `name`, `time` (Unix seconds), a full `scene` snapshot, and `thumb` (a base64 PNG).
  Omitted when empty.

## Settings (`%APPDATA%\puppeteer\settings.json`)

`Settings` in `src/settings.rs`. Every field has a default (`#[serde(default)]`), so old files keep loading.

| Field | Meaning |
|---|---|
| `ollama_host` | Ollama server address (default `http://127.0.0.1:11434`) |
| `model` | Main model. Empty = best installed; `openrouter:<id>` = cloud |
| `vision_model` | Model for pictures. Empty = automatic |
| `openrouter_key` | The OpenRouter API key. It is stored only here |
| `remote_models` | Cloud models shown in the model menu |
| `copilot_open` | Whether the Copilot panel is open |
| `review` | Check & fix AI animations |
| `route_quick`, `quick_model` | Send quick pose edits to a small model (empty = biggest installed up to about 4.5B) |
| `budget_usd`, `spend_month`, `spend_usd` | Monthly cloud budget (0 = none) and this month's spending (`"YYYY-MM"`) |
| `mcp_enabled`, `mcp_port` | MCP server switch and port (default off, 47811) |
| `voice_speak` | Speak confirmations after voice requests |

The OpenRouter key can also come from the `OPENROUTER_API_KEY` environment variable when the setting is empty.

## Other files in `%APPDATA%\puppeteer`

| Path | Contents |
|---|---|
| `autosave.pup` | A normal scene file written every 45 s while there are unsaved changes. It is removed on a clean save or exit |
| `library\characters\<name>.json` | A `Character` |
| `library\poses\<name>.json` (+ `<name>.png`) | `Pose { name, bones: [[bone name, [9 values]], ...] }` and its thumbnail |
| `library\clips\<name>.json` | `Clip { name, bones: [[bone name, [9 FCurves]], ...] }` |

Library names are sanitised by `library::safe_name`. Poses and clips are applied by bone name, so they move between
characters that share bone names, such as Pip and Robot.

## Copilot command language

Models answer with one JSON object, validated against `copilot::command_schema()`:

```json
{"reply": "Pip nods twice.",
 "commands": [
   {"action": "animate", "target": "Pip", "bone": "Head", "channel": "rx",
    "keys": [[1, 0], [6, 20], [12, 0], [18, 20], [24, 0]]},
   {"action": "play"}
 ]}
```

`target` is always the **character** name, and `bone` names a bone in it. Actions (`copilot::ACTIONS`):

| Action | Fields |
|---|---|
| `add_character` | `template` (pip, robot, dog, bird, snake, lamp, ball, "pip waving", "bouncing ball"), `name`, `position` [x, y] |
| `delete_character` | `target` |
| `rename` | `target`, optional `bone`, `name` |
| `pose` | `target`, `bone`, `rotation` / `translate` / `scale` (2–3 numbers); `mode: "add"` for relative; `frame` also keys |
| `key` | `target`, optional `bone` (none = all bones), optional `frame` |
| `animate` | `target`, `bone`, `channel` (`tx`..`sz`), `keys` [[frame, value], ...], `interp` (smooth, linear, step); or `template` for the ready-made animations |
| `clear_keys`, `reset_pose` | `target`, optional `bone` |
| `set_frame` | `frame` |
| `set_range` | `start`, `end`, optional `fps` |
| `set_color` | `target`, `bone`, `color` (a name or `#rrggbb`) |
| `add_bone` | `target`, `parent`, `name`, `position`, `shape`, `size`, `color` |
| `play`, `stop`, `undo`, `redo` | none |
| `view` | `view`: front, side, top, perspective, fit |
| `chat` | none: the answer is only `reply` |

Parsing is lenient because small models have habits:

- Names are matched loosely by `copilot::find_bone`, which also understands plain words such as "left elbow".
- Numbers may arrive as strings.
- A 2-vector is filled to 3.
- A bare command object without the `commands` wrapper is accepted.

The MCP `run_commands` tool accepts the same commands.

## Pose table (Pictures to poses)

The planner answers `{"poses": [{"frame": 12, "bone": "UpperArm.R", "rotation": [0, -70, 0]}, ...]}`
(`refpose::plan_schema`). `refpose::parse_rows` is lenient:

- It skips a `<think>` block and prose around the JSON.
- It accepts `rows` in place of `poses`.
- It accepts numbers written as strings and rounds frames.
- It drops rows without a bone.

When the table is applied, joint limits still hold, and unknown bones are reported.
