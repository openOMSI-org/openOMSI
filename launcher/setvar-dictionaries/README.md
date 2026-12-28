# Setvar dictionaries

These UTF-8 JSON files contain labels for vehicle variables and their options. They contain no bus models or game textures.

| Language | JSON |
| --- | --- |
| English | [setvar-dictionary.en.json](setvar-dictionary.en.json) |
| Simplified Chinese | [setvar-dictionary.zh.json](setvar-dictionary.zh.json) |
| German | [setvar-dictionary.de.json](setvar-dictionary.de.json) |

In the desktop launcher open **Drive → Setvars → Dictionaries**. Choose a language and select **Use bundled dictionary** to work offline. **Check now** compares the selected file on openOMSI’s main branch with the installed community copy. It downloads the JSON for comparison and waits for **Install** to apply it. **Download** installs directly. No update runs in the background.

To save a standalone copy, select a file above and use GitHub's **Download raw file** button. You can import it as a personal dictionary. Personal entries override community entries, so use the community section for labels you want to update regularly.

## Contribute

Edit only the language you know. Match the folder under `Vehicles` or use a full relative bus path. Preserve variable names and values. Test on the bus, mention the model and repaint in the pull request and omit game files. See the [format and precedence](../../docs/LAUNCHER.md#part-names-and-setvars).

Submit changes to this directory in the openOMSI repository. The dictionaries are distributed under the [MIT license](LICENSE).
