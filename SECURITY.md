# Security & Privacy Policy

## Privacy Guarantee

- **Zero Telemetry:** Wally does not collect analytics, crash dumps, or usage metrics.
- **Minimal Network Surface:** Network calls occur only to the user's configured `PhotoSource` (currently Bing Daily Feed; Wikimedia Commons POTD planned for `v0.5`).
- **Least-Privilege Execution:** Windows Task Scheduler tasks run under the current user's `InteractiveToken` with `LeastPrivilege` (no UAC elevation required).
- **Local-Only Storage:** All settings, metadata, and cached images live strictly inside `%LOCALAPPDATA%\wally`.

## Reporting a Vulnerability

Please report security issues privately by emailing **swami.mishra@outlook.com** or opening a private GitHub Security Advisory at https://github.com/swamimishra/wally/security/advisories/new rather than posting exploit details in public issues.
