# Security

The latest 0.1 Alpha and main receive security fixes on a best-effort basis. Historical snapshots are unsupported.

[Report a vulnerability privately](https://github.com/yuno7777/bleshy/security/advisories/new). Include the affected revision, platform, reproduction steps, impact and a minimized non-sensitive sample. Do not post private assets, credentials or exploit details in public issues. Coordinate disclosure with the maintainer while the fix is tested.

The scope includes file parsers, path handling, GPU and CPU resource exhaustion, worker isolation, MCP and optional network providers. Resource checks are not a sandbox. Only connect trusted clients. Run with ordinary user permissions and keep backups. Review generated commands that read or write files. Avoid opening untrusted projects alongside sensitive data.

Optional model workers and remote providers introduce separate dependencies and privacy boundaries. Verify model origins and hashes, isolate Python environments, keep remote access disabled unless required, and rotate any exposed credentials.
