# Troubleshooting

## AI Copilot

| Message | What to do |
|---|---|
| **Can't reach Ollama. Start the Ollama app or run `ollama serve`.** | Start Ollama. If it runs on another machine or port, fix the **Ollama** address in Copilot Settings. |
| **Ollama doesn't have *model*. Install it with `ollama pull` *model*.** | Run that command, or pick an installed model in the **Model** menu. |
| **Ollama couldn't run *model*; the computer probably doesn't have enough free memory for it.** | Close other programs, or pick a smaller model such as `qwen3:4b`. The Copilot already tries the next smaller installed model once ("Not enough memory for ...; switching to ..."). |
| **Ollama stopped responding while running *model*.** | The model may not fit in graphics memory. Try a smaller one. |
| **Reading pictures needs a vision model.** | Install one with `ollama pull` (the message names a recommended one), or pick a cloud model marked 👁 as the **Vision model**. |
| **no OpenRouter API key: add one in Copilot settings** | Paste a key from openrouter.ai into **OpenRouter key** and press **Test**. |
| **OpenRouter error 401 / 402 / 429 ...** | 401: the key is wrong. 402: the account is out of credit. 429: too many requests; wait a moment. |
| **This month's cloud budget (...) is used up.** | Raise **Cloud budget / month** in Settings (0 = no limit), or use a local model. |
| The answer looks wrong or a joint bends the wrong way | Leave **Check & fix AI animations** on. Use a bigger model; small local models follow instructions less well. Ctrl+Z undoes the whole answer. |

Pressing **Stop** cancels a request that's taking too long.

## Voice

| Message | What to do |
|---|---|
| **No microphone found: plug one in or check Windows' microphone privacy setting.** | Connect a microphone. In Windows Settings > Privacy & security > Microphone, allow desktop apps to use it. |
| **Voice: couldn't start Windows speech** | Windows' speech recognition (System.Speech, English) must be available. Check that PowerShell can run. |
| "Sorry, I didn't catch that" | The recogniser wasn't sure. Speak closer to the microphone, or train Windows Speech Recognition. |

## Outside AI agents (MCP)

| Message | What to do |
|---|---|
| **can't listen on port 47811** | Another program (or a second copy of Puppeteer RS) is using the port. Close it, or pick another **Port** and run `claude mcp add` again with the new URL. |
| **the app is busy (Copilot answer or playblast); try again shortly** (or a similar "busy" message) | The agent asked while the Copilot was answering or a playblast was recording. The agent can simply retry. |
| The agent gets "403" | Requests coming from a web page (with an `Origin` header) are refused on purpose. Use a desktop MCP client. |

## Files

| Message | What to do |
|---|---|
| **Open failed: not a valid scene file** / **not a Puppeteer RS scene** | The file isn't a `.pup` scene, or it is damaged. Open an older copy if you have one, or the autosave (`%APPDATA%\puppeteer\autosave.pup`). |
| **Export failed: ...** | The folder may be read-only or the disk full. Choose another place or free some space. |
| **Can't read *file*** (from `--pictures`) | Check the path, and make sure the picture is a PNG or JPEG. |

## The app

- **Recover unsaved work?** at start-up means the last session didn't close cleanly. **Recover it** loads the
  autosave; **Discard** deletes it.
- **Nothing shows in the viewport:** the app needs OpenGL 3.3. Update the graphics driver.
- **A character disappeared:** check its **(o)** visibility switch in the Outliner, then press **F** to frame
  everything.
