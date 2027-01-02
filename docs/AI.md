# Artificial intelligence (optional)

openOMSI can ask a language model what AI drivers near your bus should do next, and what passengers
say. It is off after the installation. While it is off, no thread, process or request of it exists.
While it is on and the model is slow, wrong, missing or gone, the game goes on as it does without it.

- [For players](#for-players): switch it on, models, online services, privacy
- [Limits](#limits)
- [For developers](#for-developers): crates, flow, safety, how to add a provider or a model

## For players

Everything is in **Settings → Artificial intelligence** of the launcher. Changes are saved at once and
count from the next start of the game. The launcher tells about it once when it opens, as long as it is off;
**Take a look** leads to that page, and nothing is switched on or downloaded by it.

### A model on this computer

1. Under **On this computer**, download the **AI engine**. It is the server of
   [llama.cpp](https://github.com/ggml-org/llama.cpp) (MIT licence), 18 to 33 MB.
2. Download a model. The launcher asks before every download and names its size. A download can be
   paused, goes on after a restart, and is checked against the SHA-256 in openOMSI.
3. Choose it under **Model**, switch **Use a language model** on, and press **Test the connection**.

| Model | File | Memory while it runs | MMMLU | Licence |
| --- | --- | --- | --- | --- |
| Qwen 3.5 0.8B Q4_K_M | 0.5 GB | about 1.1 GB | 44.3 % | Apache-2.0 |
| Qwen 3.5 2B Q4_K_M | 1.3 GB | about 2.0 GB | 63.1 % | Apache-2.0 |
| Qwen 3.5 2B Q5_K_M | 1.4 GB | about 2.2 GB | 63.1 % | Apache-2.0 |
| Ministral 3 3B Q4_K_M | 2.1 GB | about 3.0 GB | 65.2 % | Apache-2.0 |
| Qwen 3.5 4B Q4_K_M | 2.7 GB | about 3.6 GB | 76.1 % | Apache-2.0 |
| Gemma 4 E2B Q4_0 | 2.8 GB | about 3.7 GB, 2.2 GB of it on the graphics card | 67.4 % | Apache-2.0 |
| Gemma 4 E4B Q4_0 | 4.6 GB | about 5.7 GB, 3.9 GB of it on the graphics card | 76.6 % | Apache-2.0 |

The memory is an estimate (the file, an eighth of it and 0.5 GB). The launcher compares it with the
computer: a model *runs on the graphics card* when 3 GB of video memory stay free for the game,
*runs on the processor* when 7 GB of memory stay free, and is *tight* down to 4 GB. The graphics card
is known once the automatic setup has measured the computer.

The page puts up to two models first, chosen for your computer:

- **Recommended** is the most capable one that the graphics card has room for beside the game. Without such
  room it is the most capable of the small and medium ones that the processor can run, and with very little
  memory the smallest.
- **Smartest, but slower** is shown when the computer can run a more capable one that does not fit on the
  graphics card, and has at least 8 processor threads. It answers later and costs more frames.

*MMMLU* is a test with questions in many languages. The figures are those of the makers, not ours, for the
models before they were made smaller, and they order the recommendations. Qwen and Gemma were measured while
thinking, which the game switches off for speed, and Ministral before its last training, so small differences
mean little.

Any other model in the GGUF format works too: put the file into `ai/models` in the settings folder.

The engine uses Vulkan on Windows and Linux and Metal on a Mac with Apple silicon. Without a usable
graphics card it runs on the processor. There is no separate CUDA build: Vulkan also runs on NVIDIA
cards, and the CUDA files are many times larger. There is no engine for Macs with Intel processors,
Android, iPhone and iPad.

**Disk space** at the end of the page shows what the models and engines take. It lists models that are not in
the catalogue, downloads that were never finished and engines of older versions, each with a button to delete
it. A new version of an engine removes the old one by itself.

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
The service may charge you for every request. **Smart AI vehicles** is therefore switched off when you
choose an online service, and stays off until you switch it on. With its defaults it asks at most once in
4 seconds for each of 6 cars, one request at a time, which can be up to 5400 requests an hour. Equal
situations are asked once in 3 minutes.

### Voices and the microphone

Under **Voices**, passengers get a voice and you can answer with yours. Both are off at first, both work
with a local model as well as with an online service, and both run on your computer only.

1. Download the **Speech engine**: [audio.cpp](https://github.com/0xShug0/audio.cpp) (Apache-2.0 licence),
   47 to 96 MB.
2. Download a voice, switch **Passengers speak aloud** on, choose the voice, and press **Test the voice**.
   The test makes one English sentence. It plays nothing: with speech recognition on, it shows what was heard.
3. To talk to them, download Whisper or Parakeet and switch **Speak to the passengers through the microphone** on.
   While no model is chosen in a list, the first downloaded one is used.

| Model | For | File | Languages | Licence |
| --- | --- | --- | --- | --- |
| Supertonic 3 Q8 | voices, light | 0.2 GB | 20 of the game's; not Belarusian, Catalan, Chinese, Filipino, Georgian, Kazakh, Malay, Serbian and Thai | [OpenRAIL-M](https://huggingface.co/Supertone/supertonic-3/blob/main/LICENSE) |
| OmniVoice Q8 | voices, advanced | 1.4 GB | all of the game's | [CC-BY-NC](https://huggingface.co/k2-fsa/OmniVoice#license) |
| Qwen3-TTS 1.7B VoiceDesign Q8 | voices, described in words | 2.8 GB | Chinese, English, French, German, Italian, Japanese, Korean, Portuguese, Russian, Spanish | Apache-2.0 |
| Whisper large v3 turbo Q8 | speech recognition | 0.9 GB | all of the game's | MIT |
| Parakeet TDT 0.6B v3 Q8 | speech recognition, made for speed | 0.9 GB | Bulgarian, Czech, Dutch, English, French, German, Hungarian, Italian, Polish, Portuguese, Russian, Spanish, Swedish, Ukrainian | [CC-BY-4.0](https://huggingface.co/nvidia/parakeet-tdt-0.6b-v3#license-terms-of-use) |

- **Read the licences of the voices.** OmniVoice may not be used commercially, which also concerns videos and
  streams that earn money. Supertonic forbids some uses, such as passing its voices off as real people.
  Qwen3-TTS, Whisper and Parakeet may be used for anything; Parakeet asks for its maker NVIDIA to be named.
- A passenger keeps one voice. Supertonic has ten voices, five of women and five of men, which are played a
  little higher or lower and slower by age. OmniVoice makes a voice for the sex, the age group and the pitch.
  Qwen3-TTS gets a description of the person: sex, age, pitch, sound and manner. It can sound a little different from
  one sentence to the next.
- Qwen3-TTS is the largest of them and is meant for a graphics card with memory to spare beside the game and the
  language model. When its sentences come too late, take Supertonic.
- A voice comes from where the passenger is, and is quieter from outside the bus. A sentence that would come
  more than 8 s late is not spoken.
- The graphics card does both when **Use the graphics card** is on. On Linux with an ARM processor and on
  Macs with an Intel processor the engine has the processor only. It has no build for Windows with an ARM
  processor and for phones.
- What the engine reports is in `ai/speech.log` in the settings folder.

### What is sent, and where the key is

- Sent to the model: the speed of a car near your bus, what is ahead of it, lights, lanes, and for
  passengers their mood, character, the event and what you typed to them. Never sent: names, files,
  your position on the map, the chat of a session.
- With a model on this computer, nothing leaves it: the engine listens on `127.0.0.1` only, on a random
  port and with a random key for each start.
- The key of a service is kept apart from the settings: in the Keychain on a Mac, sealed with DPAPI on
  Windows, in the password store on Linux when `secret-tool` is installed. Otherwise it is in
  `ai-keys.json`, which only your user can read and which is *not* encrypted. The launcher says which.
- The microphone is open only while you hold its key. What you said is turned into text on your computer, in
  memory and never in a file. With an online service, that text is sent to it like a typed one.
- A key belongs to one service and address. When the address changes, the key is not sent there.
- The key is in no log, settings file, support package or message to other players.

### In the game

- **Passengers** comment on delays, jams, hard braking, the air in the bus and loud passengers, and talk
  to their neighbours. What they say to you appears as a message on the screen and is spoken when voices are on.
  What they say to each other is only heard: without voices they do not talk to each other, which also saves the
  model the work. Each has a character, a mood and a
  short memory of the ride.
- They know where they are and what goes on around them: sitting, standing, at the door or outside at the
  stop; whether the bus drives, stands at a stop or is stuck; the doors; the stops behind and ahead, their own
  and how far it is; who asked for the next stop; free seats; the delay, the time, the weather, a hard braking
  a moment ago. Questions about these are answered from the simulation's facts.
- **Neighbours tell each other about their lives**, in turns: work, family, pets, cooking, a wedding, a new flat,
  school or the grandchildren, as it suits their age. One conversation in four is about the ride. They stop when
  you speak.
- **They worry when something is wrong**: somebody has fallen, you drove past a stop, the bus gets further and
  further away from its next stop, does not move, is more than ten minutes late or is driven roughly, it is very
  cold or hot, or somebody is loud. Each of these comes up once in four minutes at most.
- Somebody complains when you drive past the stop they had asked for, or stand at a stop with the doors shut
  while they want to get off or on.
- **Who wants something of you comes to you**: now and then a passenger gets up, walks to the front and asks
  you there, for example how long it takes to their stop. They wait 18 s for your answer (Alt+T or Alt+V), react
  to it and go back to their seat, which stays theirs. They go back at once when a door opens, and get off when
  their stop comes. With a pram, a wheelchair or a walker, under the age of ten, while somebody buys a ticket, or
  in a bus whose files give no way to the driver, nobody comes; complaints are then made from the seat.
- What they say about the ride and about their lives is decided by the game. The model only puts it into your
  language, so that nobody talks about a stop or a school that does not exist. They find their own words when you ask about
  themselves, ask them for something, or talk about anything else.
- **A small text at the bottom right** names the keys to answer with, while somebody stands at your place and for
  30 s after a passenger has said something to you.
- **Alt+T** (or **Pause menu → Speak to the passengers**) opens the box to write to them. Everybody aboard
  hears it, and people who wait close to the bus. Somebody may answer.
- **Hold Alt+V** to say it into the microphone instead, or press *Microphone* in the box. Both keys can be
  changed in *Settings → Controls*. The microphone is the one chosen for voice chat.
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
| Seconds between two conversations | How long neighbours are silent before they talk again. Somebody comes to you with a question once in four of these pauses |
| Lines a passenger remembers | The length of a conversation they can follow |
| Creativity, longest answer, longest wait | The model's temperature, tokens and timeout |

They are in `ai.json` in the settings folder.

## Limits

- Small models make mistakes and repeat themselves, and some languages are beyond them. Online models are
  better and cost money.
- The advice changes how a car drives within the rules of the simulation. It does not make it break them,
  nor solve a jam that the rules cause.
- A model on this computer costs frames. Measured with Qwen 3.5 2B Q4_K_M on a laptop (RTX 4050 6 GB, 12
  threads), three runs each: 362 to 399 fps without it, 309 to 349 with it on the graphics card (1.3 GB more
  video memory), 268 to 273 with it on the processor (no more video memory). So switch **Use the graphics
  card** off only when video memory runs short, and take a smaller model when the frame rate falls.
- Passengers' words have no effect on fares, ratings or their trip.
- The facts a passenger is given are right, but a small model can still word them badly or mistake what you
  asked. Qwen 3.5 4B is clearly better at it than 2B, and 0.8B is only good for short remarks. Gemma 4 is in the
  list but has not been measured or read yet.
- Language model, voice and speech recognition together need several gigabytes. They leave the memory after
  five minutes without a word.
- Voices are heard by you only, not by the other players of a session.
- In a shared session the host's traffic takes advice. Passengers speak only to the player who has the AI.
- The app for iPhone, iPad and Mac (Swift) has no page for it. On Android only online services are possible.

## For developers

| Part | Task |
| --- | --- |
| `omsi-ai` | Providers, requests, answers and their check, downloads, keys, the local engine. Knows nothing of the game |
| `omsi-ai::speech` | The speech server: who gets which voice, sound out of words and words out of sound |
| `omsi-ai-voice` | Speaks the lines beside the frame, plays them where the speaker is, and records the driver |
| `omsi-ai-director` | Looks at the simulation, asks, and hands the answers back. Knows no interface |
| `omsi-sim::ai_traffic::advice` | What a driver sees, and the judge of every advice |
| `omsi-sim::people::talk` | Characters, moods, memory, moments, lines, and the facts a passenger knows |
| `omsi-sim::people::at_the_driver` | The way to the driver and back |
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
limit. However often a driver is told to slow down, they keep 60 % of the speed they would drive there, 80 %
on a fast road. Who was told to wait is not told so again for 20 s, and who lets a bus out holds back until it
is in its lane. What is left can only lower the speed a driver had chosen, raise it a little within the limit,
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
and an open licence. A language model also needs its `score` (MMMLU), by which `hardware::recommended` orders the
models, and `aside`, the bytes of tables that the engine never puts on the graphics card (`per_layer_token_embd`
in Gemma 4), when it has some. Voices and ears are in the same file; one with conditions needs `terms`, the address of its
licence, which the launcher shows before the download. A test checks the entries. The simulation needs no change.

### Tests

```bash
cargo test -p omsi-ai -p omsi-ai-voice -p omsi-ai-director -p omsi-launcher-api --test '*'
cargo test -p omsi-sim --lib -- advice talk_tests at_the_driver
node --test launcher/tests/smart.test.mjs
```

They use a small web server, a made-up provider and a made-up voice: no key, no model, no network, no
microphone. Two tests run the real engine and are ignored by default. They need the engine and a `.gguf` file in the settings folder that
`OMSI_USER_DIR` names:

```bash
OMSI_USER_DIR=/path/to/folder cargo test -p omsi-ai --test real_server -- --ignored
OMSI_USER_DIR=/path/to/folder cargo test --release -p omsi-ai-director --test real_model -- --ignored --nocapture
```
