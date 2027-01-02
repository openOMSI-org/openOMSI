# openOMSI notices and attribution

This file is an index of known project and third-party notices, not a replacement for their full terms or an exhaustive dependency inventory.

## Project licensing and history

The project is distributed under AGPL-3.0-only, subject to separately licensed material. The original codebase was created by usonskyyyy. The historical MIT copyright and permission notice (Copyright (c) 2026 usonskyyyy) remains in [LICENSE](LICENSE). Earlier MIT releases retain their terms. The licensing transition is recorded in [PR #2599](https://github.com/openOMSI-org/openOMSI/pull/2599). Later contributions are credited to their respective authors; see the Git history. Administrative control and intellectual property ownership are distinct.

## Community acknowledgements

Some ideas and fixes date back to public [neoOMSI](https://github.com/neoOMSI/neoOMSI) reports and pull requests that informed implementations in openOMSI. See the README acknowledgements and the rear-door boarding reference in [pax.rs](crates/omsi-sim/src/people/pax.rs). This acknowledgement does not establish direct copying or a license grant for any particular external code.

See [CONTRIBUTORS.md](CONTRIBUTORS.md) for community recognition and [dependency review](docs/DEPENDENCY_LICENSE_REVIEW.md) for outstanding release checks.

## Known third-party material

| Material | Notice or source |
| --- | --- |
| Mayconrib808 / OpenOmsi-BBS passenger adaptations | [MIT notice](docs/optional-passengers/MAYCON-LICENSE.txt) |
| Public Criisko DLSS adapter | [Historical MIT notice and provenance](docs/NVIDIA_DLSS_THIRD_PARTY_NOTICES.txt) |
| AMD FSR 1 WGSL ports | [wgpu MIT notice](crates/omsi-render/src/fsr1-LICENSE.txt) |
| AMD FidelityFX integration | [Source notices](crates/omsi-render/src/temporal/fidelityfx.rs), [frame generation](crates/omsi-render/src/temporal/framegen.rs), [SDK decision record](docs/UPSCALER_THIRD_PARTY_LICENSING.md) |
| NVIDIA Streamline integration | [Source notice](crates/omsi-render/src/temporal/streamline.rs), [frame generation](crates/omsi-render/src/temporal/dlssg.rs), [runtime scope](docs/NVIDIA_DLL_LICENSE_SCOPE.md) |
| Inter fonts | [Game](assets/fonts/Inter-LICENSE.txt), [Apple](apple/Resources/Fonts/Inter-LICENSE.txt), [launcher](launcher/ui/fonts/Inter-LICENSE.txt), [website](https://github.com/openOMSI-org/openOMSI-Website/blob/main/static/fonts/Inter-LICENSE.txt) |
| Head filters for headphones | Derived from the [SADIE II database](https://www.york.ac.uk/sadie-project/database.html), subject D1, copyright University of York; [Apache-2.0 license](crates/omsi-audio/data/hrtf-LICENSE.txt); changed by [build_table.py](tools/hrtf/build_table.py) |
| Horns, knocking, scraping, cracking glass and trolleybus gear (`crates/omsi-audio/data/sounds`) | [CC0 recordings](crates/omsi-audio/data/sounds/CREDITS.txt) from BigSoundBank, the USC Red Library and the SSE Library |
| llama.cpp and the language models in `crates/omsi-ai/src/catalogue.json` | Not part of openOMSI: downloaded by the player. [llama.cpp](https://github.com/ggml-org/llama.cpp/blob/master/LICENSE) is MIT, the models are Apache-2.0 |
| audio.cpp and the voice and speech recognition models in the same file | Not part of openOMSI: downloaded by the player. [audio.cpp](https://github.com/0xShug0/audio.cpp/blob/main/LICENSE) is Apache-2.0, Qwen3-TTS is Apache-2.0, Whisper is MIT, Parakeet TDT 0.6B v3 by NVIDIA is [CC-BY-4.0](https://creativecommons.org/licenses/by/4.0/), Supertonic 3 is [OpenRAIL-M](https://huggingface.co/Supertone/supertonic-3/blob/main/LICENSE), OmniVoice is [CC-BY-NC](https://huggingface.co/k2-fsa/OmniVoice#license) (not for commercial use) |
| Google Material Symbols | [Apache-2.0 notice](assets/icons/material/LICENSE.txt) |
| Patched GLib | [License](launcher/patches/glib/LICENSE), [copyright](launcher/patches/glib/COPYRIGHT), [patch provenance](launcher/patches/README.md) |
| HTM | [Apache-2.0 license](launcher/ui/vendor/htm-LICENSE.txt) |
| Portraits of the driver's characters (`launcher/ui/characters.webp`) | Rendered from the [Microsoft Rocketbox avatars](https://github.com/microsoft/Microsoft-Rocketbox), [MIT notice](launcher/ui/characters-LICENSE.txt) |
| Models of what passengers carry (`assets/props`) | [Made for openOMSI](assets/props/CREDITS.txt), from code, without anybody else's models or textures |
| Tools, plants, furniture and floors of the depot (`crates/omsi-cfg/src/builtin/Sceneryobjects/openOMSI Depot`) | [CC0 1.0](<crates/omsi-cfg/src/builtin/Sceneryobjects/openOMSI Depot/CREDITS.txt>), from Poly Haven |
| The driver's hands in the cab view (`assets/hands`) | [CC0 1.0](assets/hands/CREDITS.txt), from the hands of Godot XR Tools |
| The cyclists' bicycle (`crates/omsi-cfg/src/builtin/Vehicles/openOMSI_Bicycle`) | [CC BY 4.0](crates/omsi-cfg/src/builtin/Vehicles/openOMSI_Bicycle/CREDITS.txt), from "Classic Bicycle" by by__Rx on Sketchfab, changed for openOMSI |
| Passengers crying out (`crates/omsi-audio/data/cries`) | Recordings from Freesound, [CC0 1.0, with their authors](crates/omsi-audio/data/cries/CREDITS.txt) |
| jpeg-encoder | This software is based in part on the work of the Independent JPEG Group. |

Vendor binaries retain their own terms. The applicable pinned SDK licenses, allowlists and packaging configuration must be checked for each release. This index does not grant a linking exception or establish compatibility with proprietary runtimes.

## Distribution checklist

Before publishing, verify the exact shipped components, their full required notices, the applicable AGPL corresponding-source delivery mechanism, and the remote source offer where section 13 applies. Inspect the final archives, installers, application bundles, APKs and container images rather than assuming that source-tree notices are included. Preserve original notices verbatim. Review dependency licenses and asset provenance separately.

For project identity and branding, see [TRADEMARKS.md](TRADEMARKS.md). For administration, see [GOVERNANCE.md](GOVERNANCE.md).
