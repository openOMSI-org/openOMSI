# Setvar dictionaries

Use **Drive → Setvars → Dictionaries → Use bundled dictionary** to install the selected language offline. **Check now** compares the installed copy with the files on openOMSI's main branch. **Install** accepts the update. **Download** installs directly. All files for that language must load before the installed copy changes.

**Export JSON** saves a complete, portable dictionary. The personal import also accepts a single vehicle file. Importing replaces the previous personal dictionary for that language. Personal entries override community entries.

## Contribute

Pick one language and edit the smallest applicable file.

| Language | Shared labels and folder index | Vehicle files |
|---|---|---|
| English | [global.json](en/global.json) | [vehicles](en/vehicles/) |
| Simplified Chinese | [global.json](zh/global.json) | [vehicles](zh/vehicles/) |
| German | [global.json](de/global.json) | [vehicles](de/vehicles/) |

1. Find the folder containing the bus under OMSI's `Vehicles` directory. The folder name determines the vehicle family, irrespective of the displayed manufacturer, model or repaint.
2. Edit `<language>/vehicles/<folder>.json`. For a **new** folder, also add its exact name to `vehicleFolders` in that language's `global.json`. The filename must match the index, including case. Do not add a generated combined file.
3. Use a folder key for shared entries and a relative `.bus` path for exceptions. Each scope overrides only the fields it supplies. The example below illustrates both scopes with sample names.
4. Test on the actual vehicle. Submit a pull request to openOMSI naming the bus and repaint you used. Keep original variable names and numeric values. Do not include game assets.

```json
{
  "vehicles": {
    "ExamplePack": {
      "vis_ac": { "label": "Air conditioning", "category": "accessories" }
    },
    "Vehicles/ExamplePack/City.bus": {
      "vis_ac": { "label": "Roof air conditioner" }
    }
  }
}
```

The launcher build and the updater assemble these sources into the same [import format](../../docs/LAUNCHER.md#part-names-and-setvars). Only use `global` for entries that apply across packs. The dictionaries are distributed under the [MIT license](LICENSE).
