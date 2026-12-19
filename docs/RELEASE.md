[**Download Bleshy Studio**](https://github.com/yuno7777/bleshy/releases/download/v0.2.0-alpha/Bleshy-v0.2.0-alpha-windows-x64.zip) · [SHA-256](https://github.com/yuno7777/bleshy/releases/download/v0.2.0-alpha/SHA256SUMS.txt) · [Setup and MCP](https://github.com/yuno7777/bleshy/blob/v0.2.0-alpha/docs/START_HERE.md)

## Conversational Studio (v0.2.0-alpha)

Select a part in the viewport, open **Chat**, and try **Give this dial a brushed brass finish**. Preview the proposed finish before you accept it. Use **Ctrl+Z** to go back.

![Studio chat with a sample conversation](https://raw.githubusercontent.com/yuno7777/bleshy/v0.2.0-alpha/docs/milestone7/scene-chat.png)

### What's new

- **Chat with Codex or an OpenAI API model.** Choose a provider in Settings. Codex uses your installed CLI's ChatGPT sign-in. OpenAI API keys are session-only and billed separately. Existing custom endpoints remain available.
- **Keep conversations with local projects.** Codex and OpenAI API save separate transcripts and send recent turns plus basic selection details. Custom endpoint history is temporary.
- **Edit with more confidence.** Stable semantic IDs help agents follow parts through detail upgrades. Regional edits honor parent locks. Undo and redo stay isolated during transactions.
- **Export safely.** GLB files are replaced only after a complete write. Rust clients can keep a frozen export snapshot while editing or restoring the live scene.
- **Recover from MCP errors.** Inspect changed objects and fields, see which batch command failed and identify skipped steps.
- **Check a fresh Windows install.** The package verifier now tests the example and MCP entry points with isolated profiles and a system-only PATH.

### Install on Windows x64

Download **Bleshy-v0.2.0-alpha-windows-x64.zip** and **SHA256SUMS.txt** below. Compare the ZIP's SHA-256 with the checksum, extract to a new folder and open **Bleshy.exe**. The portable build is unsigned. Back up important projects before upgrading. Native creation works offline without an AI account.

### Alpha limits

Chat proposes selected-part finishes and generation briefs. Streaming and arbitrary scene edits are not available. A finish replaces textures with an opaque, non-emissive material. Local chat files are plaintext. Generation uses a bounded procedural vocabulary. Windows x64 is the tested desktop platform.

[Chat setup](https://github.com/yuno7777/bleshy/blob/v0.2.0-alpha/docs/milestone7/README.md#scene-chat-experimental) · [MCP guide](https://github.com/yuno7777/bleshy/blob/v0.2.0-alpha/docs/INTEGRATION.md) · [Full changelog](https://github.com/yuno7777/bleshy/compare/v0.1.0-alpha...v0.2.0-alpha)
