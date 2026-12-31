# The depot

Makes the map *openOMSI Depot* and its objects, which are built into the game.

- `props.py`, run by Blender: fetches the models from Poly Haven (CC0), thins them out and packs
  their pictures into one sheet, in a work folder.
- `trees.py`, run by Blender: pictures of Poly Haven's trees (CC0) for the woods, in the same folder.
- `textures.html` (run by `textures.mjs` in Chrome): paints the other pictures. It wants the
  photographs named in the objects' `CREDITS.txt` (`_diff`, `_nor` and `_arm`, 1k) in `<work folder>/raw/tex`.
- `kit.py` and `build.py`: the models, what one bumps into, and the `.sco` files.
- `around.py`: what lies round the depot, street, business park, woods, fields and town. It also says where
  `map.py` puts the street's pieces, the parked cars and the trees that stand alone.
- `sounds.py`: how it sounds. The scripts that move the doors lie beside the objects and are
  written by hand.
- `map.py`: the map with its bays.

```sh
blender -b -P tools/depot/props.py -- <work folder>
blender -b -P tools/depot/trees.py -- <work folder>
tools/depot/make.sh <work folder>
```

A change of `build.py`, `around.py` or `map.py` needs the last line only.
