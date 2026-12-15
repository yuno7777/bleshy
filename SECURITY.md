# Security Policy

## Reporting a Vulnerability
Please report security issues privately via the repository's security advisory channel rather than opening a public issue. Include reproduction steps, malformed asset fixtures (if applicable), and affected commit hashes.

## Security Model & Threat Surface
Bleshy treats **all external asset files** (glTF, GLB, OBJ, STL, PNG, HDR, native `.bscene.json`), **shader/material graphs**, and **AI agent commands** as untrusted inputs:

1. **Bounded Memory & Computation:** `ResourceBudgets` strictly caps vertex counts, triangle counts, subdivision levels, SDF grid resolutions, texture dimensions/decoded bytes, material graph node counts/depths, and scene hierarchy depths before allocation.
2. **Path Traversal Prevention:** Asset importers and command file writers canonicalize and reject `..` traversal or external URI escapes outside configured asset roots.
3. **No Arbitrary Code Execution:** Native asset files and material graphs are strictly declarative data; no embedded scripting VM or raw untrusted WGSL injection is permitted in Milestone I.
4. **Memory Safety:** `#![forbid(unsafe_code)]` across workspace crates; fuzz targets and property tests cover parsers and geometry kernels.
5. **Credential Hygiene:** Core local execution uses zero cloud accounts or credentials; errors and logs never serialize environment secrets.
