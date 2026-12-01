# Extending Puppeteer RS

Every change should come with unit tests (`cargo test -j 1`) and a look at the running app. The start-up flags in
[Building and testing](building-and-testing.md) help with the second.

## Add a character template

1. In `src/templates.rs`, write `fn my_char() -> Character`.
   - Use the `add(&mut c, name, parent, offset, part)` helper, one call per bone.
   - Add the root bone first. A parent must come before its children.
   - Put body parts in the bone frame with `Part::new(shape, size, offset, rot, color)`. Sizes are in cm; Z is up.
   - Name left/right pairs `Something.L` / `Something.R`, so mirror, symmetry and the libraries work.
   - Set `limits` on joints that only bend one way.
2. Add a `Template { name, about, build: my_char }` to `CHARACTERS`. It then appears in the **Add** menu
   automatically.
3. Let the Copilot add it: `copilot::apply` maps `add_character`'s `template` text to a builder by keyword (pip,
   robot, dog, bird, snake, lamp, ball, "pip waving", "bouncing ball"). Add a branch there before the `pip` fallback,
   add the name to the `add_character` line of `system_prompt`, and extend the template loop in the
   `characters_and_questions` test.
4. Add a test: the rig is valid (parents before children), and `world_matrices` places the parts above the floor.

If the new rig reuses Pip's bone names (as Robot does), Pip's library poses and clips and `POSE_GUIDE` apply to it
unchanged.

## Add a Copilot action

1. Add the name to `copilot::ACTIONS`. The schema's `enum` comes from it.
2. If the action needs a new field, add it to `Command` as an `Option<...>` with `#[serde(default, skip_serializing_if = "Option::is_none")]`, and to
   `command_schema`.
3. Handle it in `copilot::apply`:
   - Return `(log line, Effect)`, or `Err(message)` for the log.
   - Use `find_character`, `find_bone` and `num` / `vec3` for lenient input.
   - Respect joint limits.
4. If it doesn't change the scene, add it to `is_mutating`'s list, so it doesn't count as an edit.
5. Document it in `system_prompt` (one line in COMMANDS). If small models often get it wrong, add it to one of the
   worked examples.
6. If it needs the UI (camera, playback, undo), return a new `Effect` variant and handle it where the app applies
   effects (`src/app/copilot_ui.rs`).
7. Tests: a parse test, an `apply` test on a template scene, and a malformed-input test.

The MCP `run_commands` tool and voice requests get the new action for free.

## Add an MCP tool

1. In `src/mcp.rs`, add the definition to `tools()`: `name`, `description` (written for an AI agent: say what it
   returns and when to call it), and an `inputSchema`.
2. In `src/app/mcp_ui.rs`, add a branch to `App::mcp_call`:
   - Send `text(...)`, an image `Content`, or `Err(...)` on `reply`.
   - For results that need later frames (screenshots, recordings, model answers), park the sender in `McpState`
     with an `Instant`, then answer it from the relevant poll function or time out.
   - Refuse with a clear "busy" error rather than queueing when it would clash with a Copilot answer or a playblast.
3. Call `copilot_note("Agent: ...")` so the user sees what the agent did.
4. Tests: `tools/list` contains the tool, and `handle_rpc` passes arguments and errors through.

## Add a UI window or panel

The pattern used by every feature since the first release:

1. Create `src/app/my_feature.rs` with a state struct (`#[derive(Default)] pub struct MyState { pub open: bool, ... }`)
   and an `impl App { pub(super) fn my_window(&mut self, ctx: &egui::Context) { ... } }` block.
2. In `src/app.rs`, add `mod my_feature;`, a field `my: my_feature::MyState` on `App`, and its default in
   `App::new`.
3. Call `self.my_window(ctx)` in `update` alongside the other windows, inside the `if !self.recording()` block, so
   it hides during playblasts.
4. Open it from a menu item (`menu_bar`) and, if it is useful, a key in `shortcuts`. Check the key is free first
   (the current keys are in [Keyboard and mouse](../user/keyboard-and-mouse.md)).
5. Any change to the scene calls `self.checkpoint()` once first (undo) and sets `self.needs_eval = true`.

Use plain text in labels. egui's default font lacks some symbols, so check that arrows and similar characters
render.

## Add an export format

Model it on `src/gltf.rs` or `io::obj_text`:

- Write a pure function from `&Scene` to bytes or a string, and unit-test it.
- Get the geometry from `prims::part_mesh(shape, size)` and the bone transforms from
  `Character::world_matrices()` after `evaluate(frame)`.
- Add a `File` menu item that shows an `rfd` save dialog and writes the file. Report success or failure in
  `self.status`.

## Add a check

Add a rule to `checks::check_character`. Write its message as a fix the model can act on ("raise the hips (Hips tz)
or bend less"). It is then used automatically by **Edit > Check animation**, the Copilot's check-and-fix round and
the MCP `check_scene` tool.
