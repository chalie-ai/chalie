SOURCE: audit note `~/notes/chalie-port/14-channels-media-providers.md` — §0 premise corrections, §1 the 19-surface edge table, §2.1 and §2.6 the local-AI stack, §4 rows 17/19/21, §6 open questions 1, 2, 4, 7, 10 and 16 — compressed here; plus monolith §12.5's `capabilities/` and `configs/` rows and its "channel means two unrelated things" paragraph, and §12.10's Local-AI and voice-contract bullets, all four moved verbatim from python-surface.md; plus decisions.md rows **11** and **14**. Every number, `path:line`, quoted string and verdict is as measured; nothing re-derived.
LOAD-WITH: decisions.md (#11 #14 #7 #12), providers.md, runtime.md, layers.md (long-lived I/O loops), config-identity.md (§12.13 config layers), desktop.md (a sidecar must be signed and notarised)

# CHANNELS, MEDIA AND THE FIVE TRANSPORTS — decision 11's and decision 14's open ground

Nothing here has a Laravel-for-Rust surface: the corpus has **zero** hits for Telegram or iMessage drivers, and **zero** for onnx/inference/model runtime (§4 rows 17 and 19). This chunk exists because decisions 11 and 14 are the two OPEN rows that name it.

## The five message transports — 5,419 lines, decision 11

| capability | files/LOC (monolith §12.5) | the audit's per-surface count | inbound | outbound | auth |
|---|---|---|---|---|---|
| mail (IMAP + SMTP + CalDAV + CardDAV) | 2,881 | 2,919 whole mail capability — `imap_handler.py` 569, `caldav_handler.py` 745, `carddav_handler.py` 340 | UID **watermark** poll (unreachable — see the audit) + tool-driven `search`/`read`; CalDAV reports with RRULE expansion; address-book sync → `data_graph kind='contact'` (101) | SMTP 587/STARTTLS, drafts, reply, forward; calendar create/update/delete, free/busy, attendees; contacts read-only | app password; provider table + custom host (`providers.py` 145); same account password for calendar/contacts, `{username}` URL template |
| ubiquiti (UniFi) | 697 | 695 | console poll on demand | device/client/WLAN/port-forward/rule mutations | UI.com user+password, **2FA → blocking `AskUser`, no timeout** |
| telegram | 591 | 588 (`bot_api.py` 75, `reply_wait.py` 199) | **on-demand long-poll** `getUpdates`: setup code, reply wait | `sendMessage`, `sendVoice` | bot token in the URL path, encrypted in `tool_configs` |
| home (Home Assistant) | 563 | 560 (`requests` 153 + **`websocket-client`** 167) | persistent WS `subscribe_events: state_changed`, ping keepalive, backoff 5→60 s | `POST /api/services/…`, automation trigger | Long-Lived Access Token, optional `verify_ssl` |
| imessage | 252 | 252 | **none** | `send … to targetBuddy` via `subprocess` → `osascript`, fixed AppleScript on stdin, values as `argv` | macOS Automation consent (`-1743`); handle encrypted |

- Same five capabilities, two denominators: the plan counts whole capability trees (§12.5: **24 files / 5,419 lines**), the audit counts surfaces and includes shared helper files. Both are kept; do not "average" them.
- The five plugins are plugins: `manifest.yaml` stays as the Brain UI credential-form contract, the `entry_class` string indirection dies → runtime.md §12.5.
- Media behaviour is part of the contract: mail `extract_attachments`/`attachment_meta`, Telegram multipart voice upload with incoming media **named by kind, never fetched**, iMessage text + audio file path, ICS and vCard as text.
- Framework fit (§4 row 17): `notifications.md:22` ships **email, SMS, Slack** and "custom package channels such as Discord", with "Writing a channel" (`:15`); `sms.md` is Twilio-shaped; **there is no Telegram or iMessage driver anywhere in the corpus** → **NONE — hand-write**.
- The Home Assistant websocket is the shape the framework cannot host: decision 11 says it plainly — *"the HA permanently-connected inbound socket is neither a queue job nor a schedule"*. The runtime answer (Tokio tasks plus `ticks.every(…)`, and why `task::background` is *not* a queue substitute) is in layers.md §2.4(c).
- What does **not** exist, so nobody ports it from the plan's assumptions: no WhatsApp, no Slack, no Discord, no Signal, no Matrix — zero grep hits for `whatsapp|slack|discord|signal-cli|matrix`; no cameras, no Frigate, no RTSP/ONVIF — zero hits for `frigate|camera|rtsp|onvif`.
- **Decision 11, verbatim (OPEN):** "who owns the five message transports, **5,419 lines**" → consequence: "a pass-11+ row; the HA permanently-connected inbound socket is neither a queue job nor a schedule"; blocked-by "—". The audit's own extension of it (§6 q16): are Telegram, iMessage, Home Assistant and UniFi **flag-off at 2.0.0**, and in what order do they come back? Feature flags do not exist in the Python backend (zero grep hits) and `#[flag]` is the framework's answer.
- Context for sizing: this edge is not a rim. The audit's union of the file groups in §1 is **187 files / 30,476 lines — 43% of the 70,348-line backend**.

## The naming hazard — "channel" means two unrelated things (moved verbatim from §12.5)

- **"Channel" means two unrelated things in the code being ported**: `configs/channels/` = the LLM prompt/agent channels a turn runs on (one audit counts 13 modules, the other 14 configs — reconcile before writing Rust config sections); `capabilities/` = the message transports. One Rust word must not cover both.
- The audit's side of the reconciliation (§0(a)): `backend/configs/channels/` holds **13 config modules** (`user, scheduled, pim, subtask, code_agent, web_browse, web_search, vision, thread_gist, memory_step, memory_hygiene, user_synthesis, external_agent` — 945 lines + `__init__.py` 60 + `_common.py` 17). Those are **LLM prompt/agent channels**: the `transcript.channel` namespace a turn runs on (`configs/enums/channels.py`, 112 lines), each bound to a provider tier. They have nothing to do with Telegram.
- `configs/` overall: **25 files / 1,671 lines** — channel prompt configs + 9 enums (monolith §12.5).

## Pointers

- Media, OCR, the 2,708-line on-device model stack and decision 14 -> **media-ocr.md**.
- Long-lived I/O loops are not queue jobs (the runtime answer) -> layers.md §2.4(c).
- Provider wire, retry, vault -> providers.md.
- Sidecar mechanics, signing, notarisation (decision 12 deferred past v2) -> desktop.md.
- Five configuration layers, `CHALIE_HOME`, `src/config/filesystem.rs` -> config-identity.md.
- Audit note: `~/notes/chalie-port/14-channels-media-providers.md` (326 lines; §0 premise corrections, §1 the 19-surface edge table, §5.1 the plan edits it asked for, §6 16 open questions for Dylan).
