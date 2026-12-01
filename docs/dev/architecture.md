# Architecture

Puppeteer RS is a single Rust binary (`puppeteer`) built on eframe/egui 0.31 with the glow (OpenGL 3.3) renderer
and glam for maths. There is no async runtime. Slow work (model requests, speech, the MCP server, GIF encoding) runs on
plain threads and talks to the UI thread through `std::sync::mpsc` channels, then calls `ctx.request_repaint()` to
wake it.

Conventions used everywhere: centimetres, Z up, floor at z = 0, characters face -Y, a character's left is +X.
Rotations are Euler degrees, relative to the parent bone.

## Module map

### Core model (no UI)

| Module | Responsibility |
|---|---|
| `src/rig.rs` | `Scene`, `Character`, `Bone`, `Part`. Nine channels per bone (`tx..sz`), forward kinematics (`world_matrices`), `evaluate(frame)`, joint limits, mirror pairs, key editing helpers |
| `src/anim.rs` | `FCurve` and `Key`: Smooth (overshoot-free), Linear and Step interpolation, and cycles |
| `src/ik.rs` | Two-bone IK (`chain`, `default_pole`, `solve`) for shoulder-elbow-hand and hip-knee-foot |
| `src/prims.rs` | Body-part meshes (box, ball, cylinder, capsule, cone) at real size with smooth normals, cached by shape and size |
| `src/mesh.rs` | Triangle mesh type, bounding boxes |
| `src/templates.rs` | Ready-made characters (`CHARACTERS`) and the starter animations |
| `src/checks.rs` | Animation checks, the review prompt, quick-edit routing (`classify`) and cost helpers |
| `src/library.rs` | Character, pose and clip libraries on disk; `Clip::apply` by bone name |
| `src/refpose.rs` | Pose table (`PoseRow`): its planner prompt and schema, lenient parsing, applying it as keys, and where reference planes stand |

### Files and output

| Module | Responsibility |
|---|---|
| `src/io.rs` | `.pup` load and save (atomic), versions, OBJ export of the current pose |
| `src/gltf.rs` | Hand-written glTF 2.0 binary export (`glb`): node tree, meshes, sampled animation |

### AI and integration

| Module | Responsibility |
|---|---|
| `src/copilot.rs` | Command language: `Command`, `ACTIONS`, `command_schema`, `system_prompt`, `describe_scene`, `apply`, `StreamParser`, `parse_simple` (instant commands) |
| `src/llm.rs` | Worker thread: `Client`, `Request`, `Event`; Ollama chat and streaming, model picking, picture description, pose planning |
| `src/openrouter.rs` | OpenRouter: SSE streaming, model catalogue with prices, key check, usage and cost |
| `src/mcp.rs` | MCP server (streamable HTTP, JSON-RPC) on 127.0.0.1 with Origin checks; tool definitions |
| `src/voice.rs` | Windows speech helper process (System.Speech through PowerShell), fixes for mis-heard words, transport commands |
| `src/settings.rs` | `Settings` in `%APPDATA%\puppeteer\settings.json` |

### Rendering and UI

| Module | Responsibility |
|---|---|
| `src/camera.rs` | Orbit camera (Z up), `View` projection, ray/plane picking |
| `src/render.rs` | OpenGL renderer, drawn inside an egui `PaintCallback` |
| `src/app.rs` | `App`: menus, viewport (rings, IK handles), outliner, inspector, timeline, graph editor, undo, shortcuts, start-up flags |
| `src/app/copilot_ui.rs` | Copilot panel, settings, event handling, applying commands, check-and-fix round |
| `src/app/dopesheet.rs` | Dope sheet, pose copy/paste/mirror, hold, loop, scale timing |
| `src/app/onion.rs` | Onion skins and the motion trail |
| `src/app/history.rs` | Autosave, crash recovery, versions window, thumbnails |
| `src/app/library_ui.rs` | Library window |
| `src/app/refpose_ui.rs` | Pictures to poses window and reference planes |
| `src/app/playblast.rs` | Playblast and turntable recording, GIF and PNG writing, burn-in |
| `src/app/mcp_ui.rs` | Carries out MCP tool calls on the UI thread; MCP settings |
| `src/app/voice_ui.rs` | Talk and Hands-free buttons, transport commands, spoken confirmations |

The `app/*` modules are `impl App` blocks split by feature. Each owns a small state struct held in a field of `App`
(`dope`, `onion`, `history`, `lib`, `refs`, `blast`, `mcp`, `voice`, `copilot`).

## The frame loop

`App::update` (in `src/app.rs`) runs once per frame:

1. **Poll background work:**
   - `copilot_poll` reads model events.
   - `mcp_sync` starts or stops the server to match the settings; `mcp_poll` handles tool calls.
   - `voice_poll` reads what was heard.
   - `handle_screenshots` routes viewport screenshots to the playblast, the MCP `render_frame` tool, or a thumbnail.
   - `playblast_tick` advances a recording.
   - `autosave_tick` writes the autosave when due.
   - `handle_dropped_files` and `shortcuts` handle input.
2. **Advance playback** and re-evaluate the scene (`Scene::evaluate`) when the frame changed.
3. **Draw panels:**
   - Menu bar, status bar, timeline, graph editor and dope sheet.
   - The floating windows: recovery, versions, library, Pictures to poses and playblast. They are hidden while
     recording.
   - The Copilot panel, the outliner and inspector, and the viewport.

The viewport collects `DrawItem`s (one per body part, plus ghosts for onion skins) into `FrameData`. A glow paint
callback hands them to `Renderer`, which lives in an `Arc<Mutex<_>>`. Overlays (rings, IK squares, trails, reference
planes, burn-in) are drawn with the egui painter on top.

## Threads and channels

```mermaid
flowchart LR
  UI[UI thread: App::update] -- Request --> W[llm worker thread]
  W -- Event: Delta, Done, Usage, PosePlanned --> UI
  W -- HTTP --> O[Ollama 127.0.0.1:11434]
  W -- HTTPS SSE --> R[OpenRouter]
  A[External agent] -- HTTP JSON-RPC --> M[MCP server thread]
  M -- Call + reply channel --> UI
  UI -- ToolResult --> M
  V[PowerShell System.Speech helper] -- stdout lines --> VT[voice reader thread] --> UI
  UI -- stdin: ONCE / SAY / QUIT --> V
  UI -- frames --> G[GIF encoder thread] --> F[(.gif)]
```

- **llm worker** (`llm::Client`): one thread receives `Request`s (`ListLocal`, `ListRemote`, `CheckKey`, `Chat`,
  `PosePlan`) and sends `Event`s back. A cancel flag stops a stream.
- **MCP:** each HTTP request becomes a `mcp::Call` holding its own reply sender. The UI thread carries it out between
  frames. Tools that need time (`ask_copilot`, `render_frame`, `playblast`) are parked in `McpState` and answered
  once the result exists.
- **Voice:** a hidden PowerShell process runs a System.Speech script. It speaks a line protocol on stdin/stdout,
  parsed by `voice::parse_line`.
- **Playblast:** frames are captured with egui viewport screenshots, one per frame. GIF encoding runs on its own
  thread, writes a `.gif.tmp` file and renames it.

## Undo

Undo is whole-scene snapshots. `App::checkpoint` pushes a clone of `Scene` onto `undo` and clears `redo`. Any edit,
a Copilot answer, an MCP `run_commands` call, Apply as keys, or a version restore calls `checkpoint` once, so it is
one undo step. Scenes are small (tens of bones), so snapshots are cheap.

## Data flow of a Copilot request

```mermaid
sequenceDiagram
  participant U as User
  participant UI as App (UI thread)
  participant W as llm worker
  participant M as Model
  U->>UI: "make Pip wave"
  UI->>UI: parse_simple? (instant commands: no model)
  UI->>UI: classify -> quick model or main model; budget check
  UI->>W: Request::Chat(system prompt + scene description)
  W->>M: stream (Ollama JSON schema / OpenRouter SSE)
  M-->>W: tokens
  W-->>UI: Event::Delta { commands completed so far }
  UI->>UI: copilot::apply each command (one checkpoint)
  W-->>UI: Event::Done
  UI->>UI: checks::check_scene -> if problems: one review round
```
