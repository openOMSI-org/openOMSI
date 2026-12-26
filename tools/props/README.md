# Props pack

What passengers carry (the `pax_belongings` setting): bags, backpacks, a briefcase, a suitcase,
a cane, a rollator, a pram and a wheelchair. The game has models of its own of them
(`assets/props`); this builds others, from scanned and drawn ones, to put in their place: the
game reads `<piece>.glb` and `props.json` from `~/.openomsi/props` (or `OMSI_PROPS_DIR`), and
what is not there is the game's own.
Extra models are drop-in variants: `<piece>__<variant>.glb` beside the base model (for
example `wheelchair__esportiva.glb`) joins that piece's rotation at the next start, with
no `props.json` edit - see *Passenger prop models* in `docs/MODDING.md` for the height
and anchor each piece's model is made to. `props.json` may declare `tint`/`colours` for
one variant under its file stem; otherwise the piece's entry serves every variant.

## Building

```sh
npm install
SKETCHFAB_TOKEN=... node build.mjs <work dir>
```

The token is a Sketchfab account's API token (Settings, Password & API); Sketchfab only lets
signed-in accounts download. The script downloads each model of `models.json` once into
`<work dir>/raw`, then writes `<work dir>/props`:

- each model reduced to its triangle budget, rescaled to its real size, turned and moved into the
  frame the game holds it by (`anchor`), textures at most 512 px;
- `props.json`: for each piece, the materials that take a colour (`tint`) and the colours drawn
  among (linear RGB); those materials' textures are greyed so that the colour sets the hue;
- `CREDITS.txt`, which goes into the pack with the models.

## Credits

All models are licensed [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/) and were
changed as described above.

| Piece | Model | Author |
| --- | --- | --- |
| Pram | [Baby Carriage](https://sketchfab.com/3d-models/84dab97d3b90441883bfda5de6ac0dc9) | webuild |
| Wheelchair | [WheelChair](https://sketchfab.com/3d-models/f0ef4adc17ee4929b40e894c608061ea) | loichuet1 |
| Rollator | [Four Wheel Walker Rollator](https://sketchfab.com/3d-models/4ae897de26e54f2486100288371fa47d) | TapvigoEDU |
| Cane | [Walking Stick](https://sketchfab.com/3d-models/72f2a68efe0a48a7ab837455ce3d8dae) | taisya_ulyanova |
| Backpack | [Backpack](https://sketchfab.com/3d-models/5655596f9efe47deb09df57a79b44e04) | typhomnt |
| Shopping bag | [3d paper bag](https://sketchfab.com/3d-models/1ac731ec8d714f578dcecf301172def9) | mfyma |
| Handbag | [SHOULDER HANDBAG](https://sketchfab.com/3d-models/5c1fbd5bb1fd4c3f952293cd5afaf4fc) | eeelabvisual |
| Briefcase | [Brown Leather Briefcase with Buckles](https://sketchfab.com/3d-models/5e245eaff3fb45469f28eb3e354bcebd) | Enchong.Alberto |
| Suitcase | [Suitcase](https://sketchfab.com/3d-models/f191029a9ea5487daa65761e65be3b88) | arlinetjandra |
