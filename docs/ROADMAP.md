# Puppeteer RS: 10 proposed enhancements

Already built: characters as bone rigs with body parts, posing rings, keyframes, a timeline, a graph editor,
ready-made characters and starter animations, `.pup` files, OBJ pose export, and the AI Copilot (local Ollama or
OpenRouter, streamed commands, pictures, one undo step per answer).

## 1. Reference pictures → poses and blocked animation (1–9 images)

The Copilot can already read attached pictures. This turns that into a dedicated workflow for animating from
reference.

- **Pictures:**
  - Load 1–9 images: views of a character (Front / Side / Back / Top / Iso), or a sequence of frames from reference
    video.
  - For a sequence, tag each image with the frame it belongs to.
- **Reference planes:** show a picture as a see-through plane behind the character, for checking a pose against it.
- **A model per step:** pick each from local Ollama or OpenRouter.
  - A **vision model** describes the body angles in each picture.
  - A **planner model** turns that into a **pose table**: one row per picture × bone, with rx, ry and rz in degrees.
- **Review:** edit the table, then **Apply** it as keys on the tagged frames (one undo step). The Copilot can also
  refine it.
- **Builds on:** `llm::describe`, picture attachments, `copilot::apply` (`pose` with `frame`), and the starter pose
  guide in the system prompt.

## 2. Copilot "check and fix" plus cost control

- **Checks after every AI answer:**
  - Joints past their limits (item 3).
  - Feet through the floor.
  - Hands passing through the body.
  - Loops whose first and last poses differ.
  - Keys outside the frame range.
- **One correction round:** the problems go back to the model for one fix (still one undo step), as TinkerRust's
  check-and-fix loop does.
- **Cost:** a cost estimate before each OpenRouter request, the real cost after it (usage is already reported), and
  a monthly budget cap.
- **Routing:** quick edits ("bend the left knee more") go to a small fast model; full animations go to the main
  model.

## 3. IK and joint limits

- **Two-bone IK** for arms and legs: drag a hand or foot target and the shoulder/elbow or hip/knee solve, with a pole
  direction for the knee or elbow.
- **Pin feet** to the floor while the hips move, for walks and crouches without sliding feet.
- **Joint limits:** per-bone minimum/maximum for each rotation channel, set in the Inspector, with sensible defaults
  for Pip (knees bend one way only). The posing rings clamp to them.
- **Builds on:** `Character::world_matrices`, the posing rings, and the Inspector channel grid.

## 4. Onion skinning and motion trails

- **Onion skins:** see-through ghosts of the character a few frames before (blue) and after (red), with a chosen
  step and count.
- **Motion trail:** the path of the selected joint over the frame range, with a dot on each key. Dragging a dot
  changes that key.
- **Builds on:** `Scene::evaluate`, the renderer's transparent items, and the overlay painter.

## 5. Dope sheet and timing tools

- **Dope sheet:** one row per bone with key diamonds. Box-select keys and drag them in time, or scale a selection to
  speed up or slow down a section.
- **Poses:** copy and paste a pose, or **mirror** it left ↔ right (`.L` / `.R` bone pairs).
- **Cycles:** loop a channel or the whole character before and after its keys, so walk cycles repeat.
- **Hold:** duplicate the previous key on the current frame.
- **Builds on:** `FCurve::move_key`, the key lists per channel, and the timeline ruler.

## 6. Character builder and libraries

- **Templates:** more characters (a quadruped, a bird, a robot, a snake) and a symmetric builder (add a bone and its
  mirror at once).
- **Libraries:**
  - **Character library:** save a character and bring it into any scene.
  - **Pose library:** save named poses with thumbnails, then click to apply one to the selected character.
  - **Clip library:** save an animation (for example a walk cycle) and apply it to any character with the same bone
    names, as the Copilot's ready-made "wave" already does.

## 7. Playblast and export

- **Playblast:** render the frame range from the viewport to a PNG sequence or an animated GIF, with frame number and
  name burned in.
- **glTF 2.0 export** of characters with their skeletons and animation, so scenes open in Blender, game engines and
  web viewers. It's hand-written JSON plus binary buffers, with no new dependencies.
- **Turntable:** a 360° orbit playblast of the current pose.
- MP4 would need ffmpeg, which isn't installed here. PNG and GIF need nothing new.

## 8. Autosave, versions and crash recovery

- **Autosave** every 45 s while there are unsaved changes, and offer recovery after a crash.
- **Named versions with thumbnails,** stored in the `.pup` file and restorable as one undo step.
- TinkerRust already has the same code for this (`library_ui.rs`), and it can be reused.

## 9. MCP server for external AI agents

- A local Model Context Protocol server on 127.0.0.1. It's off by default, and requests from web pages are
  refused.
- **Tools:**
  - `get_scene`
  - `run_commands` (the Copilot command language)
  - `check_scene` (item 2)
  - `ask_copilot`
  - `render_frame` (PNG)
  - `playblast` (item 7)
- Claude Code, Claude Desktop, Cursor and other agents could then direct animation in the live app. TinkerRust's
  `mcp.rs` is a working template.

## 10. Voice direction

- **Talk:** push-to-talk and hands-free modes with Windows' built-in offline speech recognition ("raise the left
  arm", "key it", "play").
- **Clean-up:** fixes for animation words ("key frame" → key, numbers to digits).
- **Spoken confirmations,** plus voice transport commands (play, stop, next frame) that work without a model.
- Reuses TinkerRust's `voice.rs`. Whisper would need cmake, clang and about 150 MB, which this PC can't spare.

## Suggested order

1. **#3 IK and joint limits:** the foundation. The posing tools, the AI checks (#2) and the pose table (#1) all
   need limits, and IK makes every later posing task faster.
2. **#5 Dope sheet and timing:** the core daily workflow, and it brings the left/right mirror that #6's pose library
   reuses.
3. **#4 Onion skins and motion trails:** cheap and high value for judging motion, and it builds on the evaluation
   code.
4. **#8 Autosave and versions:** protects work before larger features land. It's quick because TinkerRust's code is
   reused.
5. **#6 Character builder and libraries:** reuses mirror (#5) and the clip copy that already exists.
6. **#2 Check and fix plus cost:** needs joint limits (#3) to be meaningful.
7. **#1 Reference pictures → poses:** the headline AI feature. By now the limits and checks keep AI poses clean.
8. **#7 Playblast and export:** turns animation into shareable output. #9's `playblast` tool depends on it.
9. **#9 MCP server:** quick to port from TinkerRust, and most useful once there's playblast and checking to offer.
10. **#10 Voice direction:** least essential and the heaviest to test (needs a microphone and real speech), so last.

**Machine limits:**
- This PC has little free RAM and disk, so builds stay single-job without the incremental cache.
- Local models larger than about 4B parameters don't fit. Live AI tests work best with a cheap cloud model such as
  Claude Haiku, and the local qwen3:4b follows instructions poorly.
