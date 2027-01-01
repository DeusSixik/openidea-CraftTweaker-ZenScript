# ZenScript (CraftTweaker) for OpenIDEA

Language support for `.zs` scripts of CraftTweaker on Minecraft 1.21.1, and the syntax of 1.12.2. Targets OpenIDEA 0.1.60 and plugin API 1.23.

## Setup

1. Install the plugin from the `.oiplugin` file.
2. Put the **CraftTweaker Probe** mod into the pack and open a world. It writes `scripts/.probe` with the items, tags,
   recipe types, events and methods of exactly this set of mods. It does so again after `/reload` and on `/ctprobe export`.
   Version 1.1.0 of the mod also writes the icons of items when a world is joined, or on `/ctprobe icons`.
3. Open the folder that contains `scripts` in OpenIDEA and trust the project.

4. Allow the plugin to read and to change the text of editors in its settings. The icons beside the code need the first
   one, and the window to choose an item needs both.

The plugin looks for `.probe` in the directories above the script, then in `scripts`, `run/scripts`,
`.minecraft/scripts` and `minecraft/scripts` of the project. A new export is picked up without a restart.

Without the export there are highlighting, the structure view, folding, snippets, syntax errors, and completion of names
from the scripts.

## Versions

The version of ZenScript is selected for every project:

1. by "Version of ZenScript" in Settings > Plugins, if it is not `auto`; a project can have its own value;
2. by `schema` in `scripts/.probe/index.json`, which CraftTweaker Probe 1.3.0 writes (`zencode-1.21`), or by the version of
   Minecraft there in older exports;
3. without an export by the scripts themselves: `zenClass`, `<ore:…>`, `import crafttweaker.item.…` and the like belong to
   1.12.2. Otherwise it is 1.21.1.

A change of the setting is applied with the next edit of a script.

For 1.12.2 there are highlighting, the structure view, folding, snippets, syntax errors as the old compiler reports them,
unused imports, completion of keywords, preprocessors, bracket handlers, global variables and names from the scripts, go to
declaration, usages and rename. Items, methods of the game and events are not known, because no mod exports them from
1.12.2, and types are not checked.

## Capabilities

All of them are optional, and can be refused in the settings of the plugin.

- `project.read` — reads the scripts of the project and the export in `scripts/.probe`. Without it only the open script is
  known.
- `editor.read` — finds out which lines are visible, to draw the icons beside them, and where the caret is.
- `editor.write` — writes the item chosen in the window into the script.

The plugin does not use the network and does not start other programs.

## Features

These are the features for 1.21.1.


- Completion of `<item:…>`, `<tag:item:…>`, `<recipetype:…>` and every other bracket handler. Items are also found by
  typing a part of the ID without the bracket.
- Icons of `<item:…>`, `<block:…>` and `<blockstate:…>` at the right edge of the editor, each at the height of its line,
  in hovers and beside the completion list.
- A click on an icon opens a window with all items to choose another one. "Choose an Item…" in the context menu of the
  editor does the same for the item at the caret, or inserts a new one.
- Completion of members by the inferred type, including expansions from other mods, with documentation links.
- `events.` and `events.register<` offer the events and write the handler. The type of its parameter is known.
- Automatic imports of classes. Unused imports are faded, and removed by a quick fix or by Optimize Imports.
- Functions for recipe types, for example `addCreateCutting`. Accept the completion, or press Alt+Enter on
  `<recipetype:create:cutting>`, and the function is added to the script.
- Hover, parameter hints, types of variables as inlay hints.
- Go to declaration opens any class, member or `<item:…>` like the source of a library, read-only: supertypes, subtypes,
  members and expansions of other mods. Classes of the standard library open with their real source. Go to type
  declaration and go to implementation work as well.
- Errors as the CraftTweaker compiler reports them, while typing: wrong types of values, arguments, results and
  conditions, missing or impossible casts, unknown classes and members, access to private members, unset `final` fields,
  wrong overrides. "Cast to" fixes a missing cast.
- Alt+Enter in a class implements an interface, implements or overrides members of the superclass, and generates a
  constructor for `final` fields. Completion in the body of a class offers the same.
- Find Usages and the number of usages for classes, members, functions, variables and `<item:…>` in all scripts. Arrows
  in the gutter lead from a member to its implementations and back. Rename changes a member together with its overrides.
- The opened sources have usages from the scripts and inheritors, also those of the game (at most 50): icons in the gutter, Ctrl+Click on a declaration
  for its usages, Go to Implementation for what extends it, and "Show Usages in Scripts" in the context menu.
- `new` lists what can be created, with the type arguments and the parameters: `List<T>()`, `string[](size, value)`.
  Types inside of `<>` that fit the parameter are listed first.
  `List<>()` without `new` or types is an error with a quick fix.
- `myList.for` becomes `for i in myList { }`, and `myMap.for` becomes `for k, v in myMap { }`.
- Warnings for unknown items and recipe types.
- Warnings for code that the compiler accepts and that crashes the script: `new Stack<…>()`, and methods of arrays such as
  `map` and `filter` with numbers and other primitives.

## Limits

- Two things are errors here although the compiler accepts them, because the game crashes when the code runs: a class
  without an implementation of a member of its interface, and one without an override of an abstract member.
- OpenIDEA does not let plugins draw pictures inside the text, so that the icons are beside it. Before the
  script is scrolled, they can be off by the height of the row with the number of usages.
- Types of results and parameters are required. The compiler accepts some functions without them and then crashes where
  they are called.
- A usage written before its declaration exists in another script is found after the script with the usage changes.
- Rename on a class or a member of Java changes only the scripts. Look at the preview.
- The compiler finds only static members with `super.`, so that overrides are generated without a call of the original.
- Find Usages of the editor (Alt+F7) does not look from files outside of the project, so that it finds nothing in an opened
  source. Use the ways above. The icons there are updated when the source is opened again.
- Opened sources are made of the export. They show declarations, not the code of Java.
- OpenIDEA does not search in files ignored by Git. Functions of other ignored scripts are then not completed, and unknown
  names are not reported.

## Build

```powershell
cargo test
cargo build --release --target wasm32-wasip2
```

Copy `target/wasm32-wasip2/release/openidea_minecraft_zenscript.wasm` to `dist/plugin.wasm`, then run
`openidea-plugin check .` and `openidea-plugin pack .`.

`tests/probe` holds a shortened export from a game with Create 6.0.11.

## The core

The analysis of scripts is the crate `zenscript-core` of
[vscode-CraftTweaker-ZenScript](https://github.com/DeusSixik/vscode-CraftTweaker-ZenScript), the repository of the extension
for VS Code. This one has only what belongs to OpenIDEA. Cargo takes the core by the tag in `Cargo.toml`. To move to a newer
one, change the tag and run `cargo update -p zenscript-core`. `openidea-plugin` must have the same tag in both repositories.

To try changes of the core before they have a tag, clone both repositories side by side and add this to the commands:

```sh
--config 'patch."https://github.com/DeusSixik/vscode-CraftTweaker-ZenScript".zenscript-core.path="../vscode-CraftTweaker-ZenScript/core"'
```

`web/picker/index.html` is a copy of `core/web/picker.html`, and a test compares them.
