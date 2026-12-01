# AI Copilot

Open the Copilot with **Ctrl+L** or the **AI Copilot** button in the menu bar. Describe a pose or an animation, for
example "Pip nods his head twice" or "raise the right arm 90 degrees", and the Copilot sets the keys for you. Each
command appears in the chat as it is applied. A whole answer is **one undo step**, so Ctrl+Z takes it all back.

Some requests run instantly, without a model:

- play, stop, undo, redo
- key it
- reset pose
- front view, side view, top view
- go to frame 12

## Choosing a model

Open the **Settings** section of the Copilot panel.

- **Local models (Ollama):** free and private; nothing leaves your computer.
  - Install [Ollama](https://ollama.com) and pull a model, for example `ollama pull qwen3:4b`.
  - The **Ollama** field is the server address (default `http://127.0.0.1:11434`).
  - The **Model** menu lists installed models that can chat.
  - If a model doesn't fit in memory, the Copilot switches once to the next smaller installed model.
- **Cloud models (OpenRouter):** Claude, GPT, Gemini, Llama, Qwen, DeepSeek and others through one key.
  - Paste your key in **OpenRouter key** and press **Test**, which shows how much has been used.
  - Search the catalogue with the filter box and add models to the **Model** menu; cloud models are marked ☁.
  - The default list includes Claude Haiku 4.5, a fast, low-cost choice.

**Privacy:** your OpenRouter key is stored only in `%APPDATA%\puppeteer\settings.json`, never in scene files. The
app sends a cloud model your request and a text description of the scene (characters, bones, current pose). It
sends no personal details.

## Pictures

Press **Picture…**, or drop images on the window, to attach 1–9 pictures, then ask, for example, "pose Pip like
this".

- A **vision model** describes the pictures, and the main model poses from that description.
- Pick the vision model in Settings (**Vision model**). Cloud models that can see pictures are marked 👁.
- Expand **What the picture shows** in the chat to read the description.

## Pictures to poses

**File > Pictures to poses...** turns reference pictures into keys.

1. **Add pictures…** (1–9). Tag each one with its view: Front, Side, Back, Top or Iso. The tag is guessed from the file name
   when it contains one.
   - Tick **Frames of a motion** if the pictures are moments in time, and give each one a frame number.
   - **show** puts a picture in the 3D view as a see-through plane around the character, for checking the pose.
     **picture opacity** sets how see-through the planes are.
2. Optionally add **Notes**, for example "he is reaching for a high shelf".
3. Pick a **Vision model** and a **Planner model**. Each can be local or cloud.
4. Press **1. Read pictures and plan poses**. The vision model describes the pictures; open **What the vision model
   saw** to read it. The planner then fills the **Pose table**: one row per frame and bone, with rotations in
   degrees.
5. Edit the table: change values, pick other bones, **+ row**, or **x** to delete a row.
6. Press **2. Apply as keys**. The character is posed and keyed on every row's frame, as one undo step.

## Check and fix

With **Check & fix AI animations** on (the default), every AI answer is checked for:

- keys past joint limits
- body parts through the floor
- loops that jump
- keys outside the frame range

If anything is wrong, the problems go back to the model for **one** correction round. The fix is part of the same
undo step.

## Quick edits and costs

- **Quick pose edits use a fast model:** short edits ("bend the left knee more") go to a small fast model. New
  animations and longer requests still go to your main model.
- **Cloud budget / month:** a limit in US dollars (0 = no limit). When a cloud model's price is known, the chat shows
  an estimate before the request and the real cost after it. When the month's budget is used up, cloud requests stop
  until next month. Raise the budget or pick a local model to continue.

## Voice

**Talk** and **Hands-free** sit next to **Send**. They use the speech engine built into Windows, which works offline
and needs no download.

- **Talk:** speak one request.
- **Hands-free:** keeps listening after each answer. Say "stop listening" to end.
- **Run directly, with no model:**
  - "play", "stop"
  - "next frame", "previous frame", "first frame", "last frame", "go to frame 12"
  - "key it", "key everything"
  - "undo", "redo"
- **Everything else** goes to the Copilot. Common mis-hearings are fixed first: "key frame" → key, "write arm" →
  right arm, spoken numbers → digits ("forty five" → 45).
- **Speak confirmations** (in Settings > Voice) reads back what happened, such as "Frame 12" or the Copilot's reply.
  Untick it for silence.

## Outside AI agents (MCP)

Claude Code, Claude Desktop, Cursor, VS Code and other MCP clients can drive the running app.

1. In Copilot Settings, tick **Let AI agents use Puppeteer RS**. The **Port** defaults to 47811.
2. **Copy** the command shown and run it in a terminal:
   `claude mcp add --transport http puppeteer http://127.0.0.1:47811/mcp`
3. Ask the agent to animate. Each tool call shows in the Copilot chat as an "Agent:" note.

The agent's tools:

- read the scene
- run Copilot commands (one undo step per call)
- check the animation
- ask the built-in Copilot
- render a frame as a picture
- record a playblast

The server listens only on this computer (127.0.0.1), refuses requests from web pages, and is off unless you turn it
on. `puppeteer.exe --mcp` turns it on for one run without changing the setting.
