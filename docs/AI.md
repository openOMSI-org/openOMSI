# Artificial intelligence (optional)

openOMSI can ask a language model what AI drivers near your bus should do next, and what passengers
say. It is off after the installation. While it is off, no thread, process or request of it exists.
While it is on and the model is slow, wrong, missing or gone, the game goes on as it does without it.

- [For players](#for-players): switch it on, models, online services, privacy
- [Limits](#limits)
- [For developers](#for-developers): crates, flow, safety, how to add a provider or a model

## For players

Everything is in **Settings → Artificial intelligence** of the launcher. Changes are saved at once and
count from the next start of the game.

### A model on this computer

1. Under **On this computer**, download the **AI engine**. It is the server of
   [llama.cpp](https://github.com/ggml-org/llama.cpp) (MIT licence), 18 to 33 MB.
2. Download a model. The launcher asks before every download and names its size. A download can be
   paused, goes on after a restart, and is checked against the SHA-256 in openOMSI.
3. Choose it under **Model**, switch **Use a language model** on, and press **Test the connection**.

| Model | File | Memory while it runs | Licence |
| --- | --- | --- | --- |
| Qwen 3.5 0.8B Q4_K_M | 0.5 GB | about 1.1 GB | Apache-2.0 |
| Qwen 3.5 2B Q4_K_M | 1.3 GB | about 2.0 GB | Apache-2.0 |
| Qwen 3.5 2B Q5_K_M | 1.4 GB | about 2.2 GB | Apache-2.0 |
| Ministral 3 3B Q4_K_M | 2.1 GB | about 3.0 GB | Apache-2.0 |
| Qwen 3.5 4B Q4_K_M | 2.7 GB | about 3.6 GB | Apache-2.0 |

The memory is an estimate (the file, an eighth of it and 0.5 GB). The launcher compares it with the
computer: a model *runs on the graphics card* when 3 GB of video memory stay free for the game,
*runs on the processor* when 7 GB of memory stay free, and is *tight* down to 4 GB. The graphics card
is known once the automatic setup has measured the computer.

Any other model in the GGUF format works too: put the file into `ai/models` in the settings folder.

The engine uses Vulkan on Windows and Linux and Metal on a Mac with Apple silicon. Without a usable
graphics card it runs on the processor. There is no separate CUDA build: Vulkan also runs on NVIDIA
cards, and the CUDA files are many times larger. There is no engine for Macs with Intel processors,
Android, iPhone and iPad.

### An online service, or a server of your own

Under **Online service**, choose the service, enter the key and the model, and test the connection.

| Service | Address used | Key |
| --- | --- | --- |
| OpenAI | `https://api.openai.com/v1` | needed |
| Anthropic | `https://api.anthropic.com/v1` | needed |
| Google Gemini | `https://generativelanguage.googleapis.com/v1beta/openai` | needed |
| Ollama | `http://127.0.0.1:11434/v1` | no |
| LM Studio | `http://127.0.0.1:1234/v1` | no |
| Compatible | any address that speaks OpenAI's *chat completions* | as the service wants it |

An address must be `https://`. Plain `http://` is accepted only for this computer and the home network.
The service may charge you for every request. With the defaults, traffic asks at most once in 4 seconds
for each of 6 cars, and equal situations are asked once in 3 minutes.

### What is sent, and where the key is

- Sent to the model: the speed of a car near your bus, what is ahead of it, lights, lanes, and for
  passengers their mood, character, the event and what you typed to them. Never sent: names, files,
  your position on the map, the chat of a session.
- With a model on this computer, nothing leaves it: the engine listens on `127.0.0.1` only, on a random
  port and with a random key for each start.
- The key of a service is kept apart from the settings: in the Keychain on a Mac, sealed with DPAPI on
  Windows, in the password store on Linux when `secret-tool` is installed. Otherwise it is in
  `ai-keys.json`, which only your user can read and which is *not* encrypted. The launcher says which.
- A key belongs to one service and address. When the address changes, the key is not sent there.
- The key is in no log, settings file, support package or message to other players.

### In the game

- **Passengers** comment on delays, jams, hard braking, the air in the bus and loud passengers, and talk
  to their neighbours. Their lines appear as messages on the screen. Each has a character, a mood and a
  short memory of the ride.
- **Pause menu → Speak to the passengers** says a line to everybody aboard. Somebody may answer.
- **Cars** within 150 m of your bus take advice: go on, speed up, slow down, brake, wait, give way, change
  lane.

### Settings

| Setting | Meaning |
| --- | --- |
| Model (vehicles, passengers) | Another model for this task; empty: the one above |
| What a driver is told | How much of the scene goes into a question; less is faster |
| Seconds between two questions of a vehicle | How often one car asks |
| Vehicles that ask | The others drive as always |
| Requests at the same time | How many questions may be under way |
| Strength of personality | How clearly the character shows |
| Seconds between two conversations | How often neighbours talk without a cause |
| Lines a passenger remembers | The length of a conversation they can follow |
| Creativity, longest answer, longest wait | The model's temperature, tokens and timeout |

They are in `ai.json` in the settings folder.

## Limits

- Small models make mistakes and repeat themselves, and some languages are beyond them. Online models are
  better and cost money.
- The advice changes how a car drives within the rules of the simulation. It does not make it break them,
  nor solve a jam that the rules cause.
- A model on the graphics card shares it with the game. If the frame rate falls, switch **Use the graphics
  card** off or take a smaller model.
- Passengers' words have no effect on fares, ratings or what they do. They are shown, not spoken.
- In a shared session the host's traffic takes advice. Passengers speak only to the player who has the AI.
- The app for iPhone, iPad and Mac (Swift) has no page for it. On Android only online services are possible.

## For developers

| Part | Task |
| --- | --- |
| `omsi-ai` | Providers, requests, answers and their check, downloads, keys, the local engine. Knows nothing of the game |
| `omsi-ai-director` | Looks at the simulation, asks, and hands the answers back. Knows no interface |
| `omsi-sim::ai_traffic::advice` | What a driver sees, and the judge of every advice |
| `omsi-sim::people::talk` | Characters, moods, memory, moments, lines |
| `omsi-app::ai`, `game_panels::speak` | The call once a frame, the messages, the panel |
| `omsi-launcher-api::llm`, `launcher/ui/js/pages/smart.js` | The launcher's page |

```text
TrafficSim::sights ──► director ──► Engine lane "vehicles"   ──► Provider (HTTP)
PeopleSim::take_scene ─► (prompt) ─► Engine lane "passengers" ─► local llama-server or a service
        ▲                                   │ worker threads, queue, pause after failures
        │ advise / speak (checked)          ▼
        └──────────── director ◄── Ticket::poll ◄── JSON checked against the schema
```

**Nothing waits.** `Director::step` runs every frame, looks at the scene four times a second, puts
questions into a queue of 16 and takes what has arrived. Worker threads do the network. A question nobody
took up in time is dropped, and an answer older than 8 s (cars) or 20 s (passengers) is not used.

**The simulation decides.** A `Maneuver` is a wish with a short life. `TrafficSim::advise` refuses or
softens it: nobody brakes or stops on a free road, nobody speeds up towards an obstacle or above the
limit. What is left can only lower the speed a driver had chosen, raise it a little within the limit,
let a bus out, or ask for a lane change that still passes every gap check. Following distance,
lights, priority and collisions are worked out after it, as always.

**Text stays text.** A passenger's line is cut to 140 characters, loses links and control characters,
passes the chat's word filter and is never repeated. It moves the speaker's mood by at most 0.3.

**Hostile input.** What people say goes into a prompt in quotes, without quotes, braces, angle brackets
or line breaks of its own. Answers must be one JSON object that fits the schema: unknown fields, values
outside the list, and more than 1 MiB are refused. There are no tools, so an answer cannot do anything else.

**Failures.** Every error is an `AiError`. After an outage a lane pauses for 15 s, then twice as long up to
5 minutes. The local engine is a separate process with lower priority. It may crash three times in ten
minutes, and it ends with the game, also when the game is killed.

### A new provider

If the service speaks *chat completions*, add a `Kind` in `omsi-ai/src/provider.rs` with its name and
address. Otherwise implement the trait `Provider` (`complete`, `models`) beside `provider/anthropic.rs`.
The launcher lists every `Kind`.

### A new model or engine version

Add it to `omsi-ai/src/catalogue.json` with a fixed revision in the address, its exact size, its SHA-256
and an open licence. A test checks the entries. The simulation needs no change.

### Tests

```bash
cargo test -p omsi-ai -p omsi-ai-director -p omsi-launcher-api --test '*'
cargo test -p omsi-sim --lib -- advice talk_tests
node --test launcher/tests/smart.test.mjs
```

They use a small web server and a made-up provider: no key, no model, no network. One test runs the real
engine and is ignored by default. It needs the engine and a `.gguf` file in the settings folder that
`OMSI_USER_DIR` names:

```bash
OMSI_USER_DIR=/path/to/folder cargo test -p omsi-ai --test real_server -- --ignored
```
