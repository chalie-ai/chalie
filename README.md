<p align="center">
  <img src="logo.svg" alt="Chalie" width="120">
</p>

<h1 align="center">Chalie</h1>

<p align="center">
  <strong>Built for day 300.</strong><br>
  An open-source personal AI that runs on your own machine. It remembers what matters, gets work done, and acts only within the rules you set.
</p>

<p align="center">
  <a href="https://github.com/chalie-ai/chalie/tags"><img src="https://img.shields.io/github/v/tag/chalie-ai/chalie?style=for-the-badge&color=FF4FA3" alt="Release"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/License-Apache%202.0-FF4FA3?style=for-the-badge" alt="License"></a>
  <a href="https://chalie.ai/guide/"><img src="https://img.shields.io/badge/guide-chalie.ai-FF4FA3?style=for-the-badge" alt="Guide"></a>
</p>

```bash
curl -fsSL https://chalie.ai/install | bash
chalie     # → http://localhost:31025
```

<p align="center"><img src="assets/chalie-hero.png" alt="Chalie at a glance: it remembers what matters across days, acts only within your Allow / Ask / Deny rules, and shows every step it takes" width="100%"></p>

## What it does

- **Plans and delegates.** Tracks a job in a live task list and hands longer work to background subagents while you keep chatting. → [Threads](https://chalie.ai/guide/threads/)
- **Remembers.** Writes and tidies its own memory, so each conversation builds on the last. → [Memory](https://chalie.ai/guide/memory/)
- **Acts within your rules.** Every action is Allow, Ask or Deny, and you set which. → [Policies](https://chalie.ai/guide/policies/)
- **Browses the web.** Drives a real browser you can watch and take over. → [Browser](https://chalie.ai/guide/browser/)
- **Reaches you anywhere.** Web, Mac app, iPhone app, Telegram and iMessage. → [Telegram](https://chalie.ai/guide/telegram/) · [iMessage](https://chalie.ai/guide/imessage/)
- **Stays private.** Runs on your machine with your choice of model, local voice and zero telemetry. → [Providers](https://chalie.ai/guide/getting-started/providers/) · [Voice](https://chalie.ai/guide/voice/)

Everything it can do → [chalie.ai/abilities](https://chalie.ai/abilities/)

## Get it

- **Linux server:** the one-liner above. → [Installation guide](https://chalie.ai/guide/installation/)
- **Mac app:** sets Chalie up on your Mac, or connects to one you already run. **iPhone app:** connects to your Chalie. → [chalie.ai/download](https://chalie.ai/download/)
- **From source:**
  ```bash
  git clone https://github.com/chalie-ai/chalie.git && cd chalie
  uv pip install --system -c backend/requirements.lock -e backend/
  ./run.sh
  ```

## Learn more

| | |
|---|---|
| **[Guide](https://chalie.ai/guide/)** | Setup, providers and everyday use. |
| **[How it works](https://chalie.ai/how-it-works/)** | What happens when you send a message. |
| **[Docs](https://chalie.ai/docs/)** | Architecture and technical reference. |
| **[Vision](https://chalie.ai/vision/)** | Why Chalie is built the way it is. |
| **[Releases](https://chalie.ai/releases/)** | What changed in each version. |

## Contributing

PRs welcome. Start with the [contributor handbook](docs/index.md), or [open an issue](https://github.com/chalie-ai/chalie/issues). Found a security issue? Read [SECURITY.md](docs/SECURITY.md).

[chalie.ai](https://chalie.ai) · [Blog](https://chalie.ai/blog/) · [X](https://x.com/chalieai) · [Reddit](https://www.reddit.com/r/ChalieAi/)

## License

[Apache 2.0](LICENSE)
