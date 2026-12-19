# Bleshy Studio for Windows x64

Extract the entire ZIP into a writable directory. Open Bleshy.exe. This unsigned Alpha needs a compatible graphics driver. No browser, account, Python, server or model pack is required for native creation.

1. In Create, enter **electronics workshop** and choose Generate locally. Start with Standard. Drag to orbit and scroll to zoom. Select a part in Object mode and use Move, Rotate or Scale. The scope menu also offers parent groups.
2. In Local edit, try **move desk closer to the window**. Review the proposal before accepting. Use Ctrl+Z to undo. Save an editable native project and export GLB for interchange. Materials in Render can differ from the editing viewport.
3. Try **walnut radio**, **portable oscilloscope** or **forest campsite**. Requests use a limited vocabulary. Some details may be omitted or simplified.

## Optional scene chat

In **Settings > AI provider**, choose Codex with an existing ChatGPT CLI login or enter a session-only OpenAI API key and a Chat Completions model ID. API usage is billed separately. For Codex, install the Codex CLI on PATH and run `codex login` before checking sign-in.

Select a part, open Chat and ask for a brushed brass finish. Review the preview before accepting. Chat shares recent messages, the scene title, selected part name and part count with the chosen provider. Transcripts for these two options are stored locally in plain text. Keep secrets out of messages.

## CLI and MCP

From PowerShell in the extracted directory, run:

```powershell
.\bleshy-cli.exe batch example.json
```

This writes radio.bscene.json and radio.glb in the current directory. Use a fresh directory to avoid replacing earlier examples.

## MCP over standard input and output

From the MCP panel copy the local client configuration, or configure the executable path yourself. Use an absolute path and restart the client after saving. This example uses forward slashes in JSON.

```json
{"mcpServers":{"bleshy":{"command":"C:/Tools/Bleshy/Bleshy.exe","args":["--mcp"]}}}
```

The CLI equivalent is bleshy-cli.exe with the single argument mcp. Each process owns a separate scene. Ask your agent to call bleshy_discover, then bleshy_exec with the following arguments.

```json
{"command":{"op":"generate","intent":"modern bedroom","quality":"standard","detail_allocation":"auto"}}
```

Use inspect_regions to find IDs, then refine_scene with root_id and intent. Ask for save_scene before closing the connection. Grant filesystem access only to trusted local clients. Remote chat and research are opt-in. Keep provider credentials outside projects and Git.

Report issues at https://github.com/yuno7777/bleshy/issues and send security reports privately through the repository Security tab.
