# AI integration

## Overview

```mermaid
flowchart TD
  T[User text / voice / MCP ask_copilot] --> S{copilot::parse_simple}
  S -- instant --> A[copilot::apply]
  S -- needs a model --> R{checks::classify + route_quick}
  R -- quick edit --> QM[quick model]
  R -- otherwise --> MM[main model]
  P[Pictures] --> V[vision model: llm describe] --> MM
  QM & MM --> W[llm worker: stream]
  W --> SP[copilot::StreamParser] --> A
  A --> C{checks::check_scene: new problems?}
  C -- yes, first round --> MM
  C -- no --> D[done: one undo step]
```

## The command language and prompt

`src/copilot.rs` holds the contract between the app and the models:

- **`command_schema()`:** the JSON schema `{"reply", "commands": [{"action", ...}]}` with `action` limited to
  `ACTIONS`. It is sent to Ollama as `format`, which turns on constrained decoding. OpenRouter gets
  `response_format: json_object`, plus the schema in the prompt.
- **`system_prompt(scene)`** teaches:
  - The world: cm, Z up, -Y forward, a character's left is +X, frames at 24 fps.
  - The 9 channels.
  - `POSE_GUIDE`: which channel and sign raise an arm, bend a knee, nod the head, and so on.
  - The command list and animation advice.
  - The current scene from `describe_scene`.
- **Two worked examples** (`EXAMPLE_REQUEST/ANSWER`, `EXAMPLE2_...`) are sent as earlier user and assistant turns in
  `llm::build_messages`, followed by the recent chat history and the new request.
- **`describe_scene`** lists each character's bones: parent, current rotation, joint limits, and which bones are
  animated. It also gives the frame range and the selection, so models use exact names.

`POSE_GUIDE` is shared with the Pictures to poses planner (`refpose::plan_prompt`). If a rig's conventions change,
update the guide, because models rely on its signs.

## Streaming and applying

`llm.rs` streams the answer:

- **Ollama:** `/api/chat` with `stream: true`, `think: false` (dropped and retried if the server rejects it),
  temperature 0.15 and `num_ctx` 8192.
- **OpenRouter:** OpenAI-compatible SSE through `openrouter::stream`.

Each chunk goes to `copilot::StreamParser::push`, which returns every command object whose closing brace has
arrived. The worker sends them in `Event::Delta`, and the UI applies them right away with `copilot::apply`, so
characters move while the model is still writing. `Event::Done` carries any commands not yet sent; the final text is
re-parsed with `parse_ai_content` as a safety net.

Before the first command, the UI takes one `checkpoint`, so the whole answer (and any fix round) is one undo step.
Each command adds a log line (ok, warning or error) under the chat message.

`apply` is lenient on purpose:

- Characters are found by exact, then partial name, else the selected one, else the only one.
- Bones are found by exact name, plain words ("left elbow", "right knee"), or a partial name.
- 2-vectors are filled to 3, and numbers may be strings.

Joint limits apply to everything the model sets.

## Model selection

`llm.rs` lists local models through `/api/tags` and `/api/show`, reading their capabilities (completion, vision).

- `pick_builder` chooses the default main model.
- `pick_quick` chooses the biggest installed model up to about 4.5B for quick edits.
- `pick_vision` chooses the vision model.
- **Low memory:** if Ollama fails to load a model, the worker retries once with `pick_smaller` and shows "Not enough
  memory for ...; switching to ...".
- **Quick edits** (`checks::classify`):
  - Animation words (walk, jump, wave, loop, seconds, ...) or more than 25 words count as a new animation.
  - A short request (14 words or fewer) with posing words (bend, raise, turn, more, ...) counts as a quick edit.
  - With **Quick pose edits use a fast model** on and no pictures attached, quick edits go to the quick model.

## Pictures

`llm::prepare_image` decodes the picture, shrinks it and encodes it as base64 PNG. The vision model gets
`DESCRIBE_PROMPT`, which asks for body facing, head, spine and limb angles. When there are several pictures, it is
told they show one subject from several views. Its description is added to the builder's prompt, and the chat shows
it under **What the picture shows**.

**Pictures to poses** (`Request::PosePlan`, `llm::run_pose_plan`) runs two stages:

1. **Vision:** each picture is labelled with its view tag and frame ("frame 12 of the motion (Side view)").
2. **Planner:** the description, the bone list and the notes go to the planner, constrained by
   `refpose::plan_schema`.

The result comes back as `Event::PosePlanned` and fills the editable table. `refpose::apply_rows` keys it in one
undo step.

## Check and fix

After `Event::Done`, `copilot_maybe_review` (`src/app/copilot_ui.rs`) runs `checks::check_scene` on the scene before
and after the answer. It keeps only **new** problems, so problems that existed before the answer aren't blamed on
the model. If there are any, and review is on and this was the first round, it sends `checks::review_prompt` (the
original request plus the problem list, "send ONLY the commands that fix them") to the same model. There is only one
fix round. The checks are:

- keys outside the frame range
- cycles whose first and last values differ by more than 1
- keys past joint limits
- body parts more than 1.5 cm below the floor (sampled every 2 frames)

## OpenRouter

`src/openrouter.rs`:

- Model ids are written `openrouter:<vendor>/<model>` in the app; `model_id` strips the prefix.
- Requests send `usage: {include: true}`, so the answer carries tokens and the exact cost.
  - `record_usage` and `take_usage` pass it to `Event::Usage`.
  - The UI adds it to `spend_usd` for the month.
- The catalogue (`ListRemote`) brings prices, used by `checks::estimate_cost`: about 4 characters per token plus 800
  output tokens.
- Before a cloud request, the budget is checked, and the estimate is shown when the price is known.
- `CheckKey` calls `/key` and reports the amount used and the limit.
- No `HTTP-Referer` or `X-Title` headers are sent, and no user details.
- `TR_OPENROUTER_URL` overrides the base URL (used by the mock-server tests).
- The key comes from the settings file, falling back to `OPENROUTER_API_KEY`.

## Voice

`src/voice.rs` starts a hidden `powershell -EncodedCommand` process running a System.Speech script. The protocol is
one line per message:

- **App to helper:** `ONCE` (listen for one utterance), `SAY <text>`, `QUIT`.
- **Helper to app:** `READY`, `LISTENING`, `NOTHING`, `HEARD <confidence> <text>`, `ERROR <message>`.

`fix_terms` corrects animation words that are often mis-heard and turns spoken numbers into digits. `transport`
recognises the commands that need no model. Everything else goes to `copilot_send`, as if typed. `speakable` turns
log lines into speech-friendly text ("cm" → "centimetres").

## MCP

`src/mcp.rs` implements the MCP streamable-HTTP transport with JSON responses only:

- Methods: `initialize`, `notifications/*` (answered 202), `ping`, `tools/list`, `tools/call`.
- It listens on `127.0.0.1:<port>` only. Requests with an `Origin` header are refused with 403, to protect against
  DNS rebinding.
- `GET` returns 405.

Tool calls cross to the UI thread as `mcp::Call` and are carried out by `App::mcp_call` (`src/app/mcp_ui.rs`):

- `run_commands` goes through `copilot_run_external`: one checkpoint and a per-command log.
- `ask_copilot` waits for the Copilot's `Done`.
- `render_frame` answers from the next viewport screenshot.
- `playblast` answers when the GIF has been written.

Calls that would clash with work in progress get a "busy" error instead of being queued.
