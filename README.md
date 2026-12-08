# DiskBotTest — Atherium + Rust Physics Fight Discord Bot

A Discord bot powered by a **pure-Atherium native backend** (`backend/fight_engine.ath`) and a **Rust runtime translator** (`src/`).

## Architecture

- **Backend (`backend/fight_engine.ath`)**: Compiled with Atherium (`atherium native`) to a standalone zero-libc ELF64 binary (`backend/fight_engine`). It is the authoritative ruleset engine:
  - Enforces **100.0 HP** starting health.
  - Enforces **0 or lower = death** and **NaN = death** (`x != x || !(x > 0.0)`).
  - Scans actions for loopholes, instant-kill cheats, godmode claims, and prompt injections, applying physics backlash recoil (`10.0` HP) and `0` damage on violations.
  - Scales damage by **attacker HP / fatigue** (`0.40 + 0.60 * (hp / 100.0)`) with a `1.15x` desperation factor at `<= 25 HP`.
- **Rust Runtime (`src/`)**: Acts as the Discord Gateway + HTTPS AI Translator:
  - Hosts slash commands (`/token`, `/fight`, `/move`, `/fight_status`) and interactive buttons/modals.
  - Routes AI adjudication requests over HTTPS to the fight starter's configured AI host (`gemini`, `openai`, `groq`, `openrouter`, `anthropic`, or custom OpenAI-compatible URL).
  - Pipes the battle state and AI rating into `./backend/fight_engine` for authoritative resolution.

## Commands

- `/token <host> <token>` — Ephemally saves your personal AI host (e.g. `gemini`) and API token. Used when you start a fight.
- `/fight <@user>` — Starts a 100 HP relative-physics fight with another user.
- `/move <action>` (or click **Submit Move**) — Submits your combat maneuver.
- `/fight_status` — Shows current HP bars and turn order.

## Setup & Run

```bash
cp .env.example .env
# Edit .env and set DISCORD_TOKEN=...
chmod +x build.sh
./build.sh
./target/release/diskbot_atherium
```
