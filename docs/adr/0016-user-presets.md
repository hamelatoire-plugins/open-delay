---
status: accepted (built)
---

# User presets are JSON files in a per-user folder

Users can save the current settings as a preset of their own, load it later from the same PRESET menu as the factory presets ([ADR 0014](0014-factory-presets.md)), and delete it. All of it is in `src/user_presets.rs`, which has nothing specific to Open Delay: the plugin passes in its name, its CLAP ID, the parameters a preset leaves alone (`presets::KEPT`) and its factory presets. Every Hamelatoire plugin copies that file unchanged, since the plugins share no crate. The design is the same as [Open Lo-fi's ADR 0016](https://github.com/hamelatoire-plugins/open-lofi/blob/main/docs/adr/0016-user-presets.md), so the family works alike.

## Where the files go

One file per preset, `<name>.json`, in:

| System  | Folder                                                    |
| ------- | --------------------------------------------------------- |
| Windows | `Documents\Hamelatoire\Open Delay\Presets`               |
| Linux   | `~/Documents/Hamelatoire/Open Delay/Presets` (the XDG documents folder, else `~/.local/share`) |
| macOS   | `~/Library/Audio/Presets/Hamelatoire/Open Delay/Presets` |

Documents is where people look for their own files and what they back up, and it's the same folder for every host, format (VST3, CLAP, AU) and plugin version. On macOS, `~/Library/Audio/Presets` is Apple's place for audio presets, which hosts and users already know. The editor's Folder button opens the folder in the file manager. Plain files can be copied, shared, synced and put under version control; a preset is shared by sending the file.

## The file

```json
{
  "format": 1,
  "plugin": "com.hamelatoire.delay",
  "name": "My Echo",
  "values": { "mode": 1.0, "time": 375.0, "feedback": 0.5, "width": 1.2 }
}
```

- `values` has every parameter, by its `#[id]`, as a **plain** value: the units the knob shows, switches as 0 or 1, choices by their index. The factory presets use the same form. Plain values stay meaningful if a parameter's range or skew changes, and they're readable and editable by hand.
- The file name is the preset's name in the menu, so renaming a file renames the preset. `name` only brings back characters a file name can't hold.
- `plugin` is the CLAP ID, so a file dropped in the wrong plugin's folder is skipped.

## Compatibility

- **Unknown IDs are ignored** (a newer version's parameters, or a removed one). **Missing IDs go back to their default**, like a factory preset that leaves a parameter out, so loading a preset always gives the same sound.
- Unknown fields are ignored. `format` goes up only for a change older versions can't read, and they skip such files.
- A file that isn't valid JSON, has a value of the wrong type, has a newer `format` or another plugin's ID is skipped, and the menu counts the skipped files. Nothing panics on a bad file.

## Behaviour

- Loading goes through the host (`GuiContext`), one gesture per parameter, like a factory preset, so it's undoable and automatable. Mix and Output (`KEPT`) are saved in the file but left where they are on loading, the same rule as the factory presets, so a preset can be auditioned at the user's own mix.
- The menu shows the selected user preset's name while every parameter matches it, then the factory preset that matches, then "Custom".
- The selected user preset's name is a `#[persist]` field (`user-preset`), so it survives closing the editor and reloading the project. It's only written from the GUI thread and by the host's state loading, never read by `process`.
- Save asks for a name and asks before replacing an existing file. The file is written to a temporary file and renamed, so a failed write never leaves half a preset. Delete asks first and removes the file.
- Names are made safe for every system's file names, and Windows' device names (`CON`, `NUL`, `COM1`…) are changed.
- All file access is on the GUI thread: when the editor opens, when the menu opens, and on Save, Delete and Folder. The audio thread never touches it.

## Considered Options

- **The host's own preset system:** it differs per host and format and doesn't move between hosts.
- **Normalized values:** what the host uses, but a range change would silently turn every saved preset into a different sound.
- **One file with every preset:** harder to share one preset, and one bad write loses them all.
- **A shared crate:** the plugins are separate repositories with no shared crate; a copied file with its tests keeps each repository building on its own.
- **`~/Library/Application Support` or a config folder everywhere:** hidden from most users, and on Windows and Linux not where people look for their files.

## Consequences

- Changing `Plugin::NAME` moves the presets folder; don't, or move the files.
- A fix to `src/user_presets.rs` has to be copied to every plugin.
- Keyboard input in the name prompt depends on the host passing keys to the plugin window, like any text field in the editor.
- `user_presets` has its own tests in the module, and `user_preset` is persisted under its key, so a session saved before this change loads with no user preset selected.
