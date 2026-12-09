# Custom Braille table manager

Installs your own [liblouis](https://liblouis.io) braille tables on a LibreBraille reader. After a restart, they appear in the braille settings next to the firmware's tables. The app also lists, updates and removes them.

It is a [bread-app](https://github.com/LibreBraille/bread-app) program, packaged with [breadpkg](https://github.com/LibreBraille/breadpkg).

## Requirements

- Braille Reader 2.6.0 build 5120. The package refuses to install on other firmware for now, as it hasn't been tested.
- bread-app-runtime 0.4-5 or later.
- bread-menuext 0.3-2 or later.

## Installing

Install the `braille-table-manager` package and restart the device. The app is in the menu as "custom braille table manager".

## Adding a table

1. Copy the table to the device's storage. Put the files it includes in the same folder.
2. Choose "add table" and pick the `.utb` or `.ctb` file.
3. Fill in the name, language and grade, and confirm.
4. Restart the device.
5. Choose the table in the braille settings.

The app looks for each include the way liblouis does: first in the folder of the file that includes it, then in the firmware's tables folder. It copies the includes it finds on storage. It uses the firmware's own tables where they are. If an include is found nowhere, the app names the missing files and installs nothing. File names cannot hold spaces, commas or folders.

The app checks the copied table with the firmware's `lou_checktable`. A table with errors is not installed, and the app shows the checker's output.

### The form

The app fills the form from the table's metadata:

- `#-display-name` gives the name. Without it, the name is the file name without its extension.
- `#+language` picks the language.
- `#+type: computer` gives computer braille.
- `#+contraction: no` gives grade 1.
- `#+contraction: partial` or `full` gives grade 2.

The language list holds the languages in the braille settings. Each one is shown with the first table that uses it.

The firmware only loads liblouis tables whose name contains "Liblouis". The app adds " Liblouis" to a name that does not contain "Liblouis" or "LibLouis". The name must differ from every table in the braille settings.

## Updating a table

Add the table again. When an installed table has a main file with the same name, the app asks "update" and the table's name. Answer yes, then restart the reader.

The app checks the new files before it replaces the old ones. If the check fails, the installed table stays as it was. The name, language and grade do not change.

## Listing and removing tables

"list or remove tables" shows each table with its language and grade. A table can also show a status:

- "restart needed": it was added or updated after the reader started.
- "not loaded": the reader did not load it.

Open a table to remove it, then restart the reader. A table that a language profile uses cannot be removed. Choose another table in that profile first.

## Files on the device

- `/opt/var/lib/braille-table-manager/tables/`: one folder per table, with its main file and copied includes.
- `/opt/var/lib/braille-table-manager/installed.json`: the installed tables.
- `/etc/braille/translators_config_model_DEFAULT.xml`: the braille settings. The app adds and removes its own entries here. Before its first change, it saves a copy as `translators_config_model_DEFAULT.xml.btm-original`.

## Building

The program builds with `cargo bread` from bread-app's repository. It needs a nightly toolchain with the `rust-src` and `llvm-tools` components, Zig and cargo-zigbuild. Packaging needs breadpkg.

```
cargo bread build -p braille-table-manager -o pkg/braille-table-manager/dist/braille-table-manager
cd pkg/braille-table-manager
breadpkg build
```

The `core` crate holds the logic and builds on any host. Its tests run with `cargo test -p braille-table-manager-core`.

## License

MIT. See [LICENSE](LICENSE).
