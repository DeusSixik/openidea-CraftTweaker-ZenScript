//! Tests with data exported by the mod from the game with Create installed (shortened).

use openidea_plugin::mock::MockHost;
use openidea_plugin::indexing::{self, DocumentIndexer};
use openidea_plugin::providers::{CompletionResolveProvider, Document, Providers, RenameProvider};
use openidea_plugin::views::{ViewEvent, Views};
use serde_json::json;
use openidea_plugin::{Position, diagnostics::DiagnosticsProvider, hover::HoverProvider, text};
use openidea_plugin::{Plugin, inlay_hints::InlayHints, language_features::LanguageFeatures};

use crate::ZenScript;
use zenscript_core::sources;
use openidea_plugin::semantic_tokens::SemanticTokens;

const FILES: &[(&str, &str)] = &[
    ("index.json", include_str!("../tests/probe/index.json")),
    ("types.json", include_str!("../tests/probe/types.json")),
    ("events.json", include_str!("../tests/probe/events.json")),
    ("brackets.json", include_str!("../tests/probe/brackets.json")),
    ("recipes.json", include_str!("../tests/probe/recipes.json")),
];

fn document(path: &str, source: &str) -> Document {
    Document { path: path.into(), language: "zenscript".into(), version: 1, text: source.into() }
}

fn at(source: &str, part: &str) -> Position {
    text::position(source, source.find(part).unwrap() + 1)
}

#[test]
fn works_in_a_project() {
    let mock = MockHost::install();
    mock.set_project_root(Some("/pack"));
    for (name, content) in FILES {
        mock.add_file(&format!("/pack/scripts/.probe/{name}"), content);
    }
    let helper = "public class Box { public this() {} public get size as int => 1; }\n\
        /** Helps. */\nfunction helper(a as int, b as string = \"x\") as Box => new Box();";
    mock.add_file("/pack/scripts/lib/helper.zs", helper);
    let source = "val box = helper(1, \"y\");\nprintln(\"\" + box.size + <item:minecraft:stick>.amount);\nprintln(missing);\n";
    mock.add_file("/pack/scripts/main.zs", source);
    mock.open_editor("/pack/scripts/main.zs", "zenscript", source, &[]);
    let doc = document("/pack/scripts/main.zs", source);

    let mut plugin = ZenScript::default();
    assert!(plugin.diagnostics(&doc).is_empty());
    let load = mock.fire_timer(crate::LOAD_TIMER).unwrap();
    plugin.handle_events(&[load], &mock.invocation());
    assert!(mock.project_notifications().is_empty(), "{:?}", mock.project_notifications());
    let check = mock.fire_timer(crate::CHECK_TIMER).unwrap();
    plugin.handle_events(&[check], &mock.invocation());
    let published: Vec<String> =
        mock.diagnostics()["/pack/scripts/main.zs"].iter().map(|problem| problem.message.clone()).collect();
    assert_eq!(published, ["Unknown name 'missing'"]);

    let definition = plugin.definition(&doc, at(source, "helper"));
    assert_eq!(definition[0].path, "/pack/scripts/lib/helper.zs");
    assert_eq!(definition[0].range.start, Position { line: 2, character: 9 });
    let hover = plugin.hover(&doc, at(source, "helper")).unwrap().markdown;
    assert!(hover.contains("function helper(a as int, b as string = \"x\") as Box") && hover.contains("Helps."));
    let hover = plugin.hover(&doc, at(source, "amount")).unwrap().markdown;
    assert!(hover.contains("https://docs.blamejared.com/1.21.1/en/vanilla/api/"), "{hover}");

    let help = plugin.signature_help(&doc, at(source, "\"y\"")).unwrap();
    assert_eq!((help.signatures[0].label.as_str(), help.active_parameter), (
        "helper(a as int, b as string = \"x\") as Box", 1,
    ));
    let whole = openidea_plugin::Range { start: Position::default(), end: Position { line: 9, character: 0 } };
    assert_eq!(plugin.inlay_hints(&doc, whole)[0].label, "as Box");
    assert_eq!(plugin.document_highlights(&doc, at(source, "box")).len(), 2);
    assert!(plugin.semantic_tokens(&doc).len() >= 7);
    assert!(mock.notifications_with_actions().is_empty());
}

#[test]
fn ignored_scripts_get_no_false_unknown_names() {
    let mock = MockHost::install();
    mock.set_project_root(Some("/pack"));
    for (name, content) in FILES {
        mock.add_file(&format!("/pack/scripts/.probe/{name}"), content);
    }
    // The script is not found by the search, like a file ignored by Git.
    let doc = document("/pack/scripts/main.zs", "fromOtherScript();\n<item:a:b>.remove();\n");
    let mut plugin = ZenScript::default();
    plugin.diagnostics(&doc);
    for timer in [crate::LOAD_TIMER, crate::CHECK_TIMER] {
        let event = mock.fire_timer(timer).unwrap();
        plugin.handle_events(&[event], &mock.invocation());
    }
    let messages: Vec<String> =
        mock.diagnostics()["/pack/scripts/main.zs"].iter().map(|problem| problem.message.clone()).collect();
    assert!(messages.contains(&"Unknown item 'a:b'".to_owned()));
    assert!(!messages.iter().any(|message| message.contains("fromOtherScript")), "{messages:?}");
}

#[test]
fn opens_sources_of_classes() {
    let mock = MockHost::install();
    mock.set_project_root(Some("/pack"));
    for (name, content) in FILES {
        mock.add_file(&format!("/pack/scripts/.probe/{name}"), content);
    }
    let source = "import crafttweaker.api.item.IItemStack;\nimport stdlib.List;\n\
        val a as IItemStack = <item:minecraft:stick>;\nval b = a.withDamage(5);\nprintln(b.commandString);\n\
        val l = new List<string>();\nl.add(\"a\");\nprintln(\"a\".trim());\n\
        interface Own { f() as void; }\nclass Impl { implements Own { f() as void {} } }";
    mock.add_file("/pack/scripts/main.zs", source);
    let doc = document("/pack/scripts/main.zs", source);
    let mut plugin = ZenScript::default();
    plugin.diagnostics(&doc);
    let load = mock.fire_timer(crate::LOAD_TIMER).unwrap();
    plugin.handle_events(&[load], &mock.invocation());

    let directory = sources::directory().unwrap();
    let mut open = |doc: &Document, at: Position| {
        let found = plugin.definition(doc, at);
        let place = found.first().unwrap_or_else(|| panic!("nothing at {at:?}"));
        let text = openidea_plugin::host::fs::read_file(&place.path).unwrap();
        let range = text::offset(&text, place.range.start).unwrap()..text::offset(&text, place.range.end).unwrap();
        (place.path.strip_prefix(&directory).unwrap().to_owned(), text[range].to_owned(), text)
    };
    let (file, name, text) = open(&doc, at(source, "IItemStack ="));
    assert_eq!((file.as_str(), name.as_str()), ("crafttweaker.api.item.IItemStack.zs", "IItemStack"));
    assert!(text.contains("public interface IItemStack : IIngredient"), "{text}");
    let (file, name, _) = open(&doc, at(source, "withDamage"));
    assert_eq!((file.as_str(), name.as_str()), ("crafttweaker.api.component.ComponentAccess.zs", "withDamage"));
    let (file, name, _) = open(&doc, at(source, "<item"));
    assert_eq!((file.as_str(), name.as_str()), ("crafttweaker.api.item.IItemStack.zs", "IItemStack"));
    let (file, name, _) = open(&doc, at(source, "List<"));
    assert_eq!((file.as_str(), name.as_str()), ("stdlib.List.zs", "List"));
    let (file, name, _) = open(&doc, at(source, "add("));
    assert_eq!((file.as_str(), name.as_str()), ("stdlib.List.zs", "add"));
    let (file, name, _) = open(&doc, at(source, "trim"));
    assert_eq!((file.as_str(), name.as_str()), ("string.zs", "trim"));
    let (file, name, _) = open(&doc, at(source, "println"));
    assert_eq!((file.as_str(), name.as_str()), ("globals.zs", "println"));

    // The sources lead to each other, and nothing in them is a problem.
    let page = document(&format!("{directory}crafttweaker.api.item.IItemStack.zs"), &text);
    let (file, name, _) = open(&page, at(&text, "IIngredient,"));
    assert_eq!((file.as_str(), name.as_str()), ("crafttweaker.api.ingredient.IIngredient.zs", "IIngredient"));
    assert!(plugin.diagnostics(&page).is_empty());
    assert!(mock.fire_timer(crate::CHECK_TIMER).is_some());

    let found = plugin.type_definition(&doc, at(source, "b.commandString"));
    assert!(found[0].path.ends_with("/crafttweaker.api.item.IItemStack.zs"));
    let found = plugin.implementation(&doc, at(source, "Own {"));
    assert_eq!((found.len(), found[0].range.start.line), (1, 9));
    let found = plugin.implementation(&doc, at(source, "f() as void;"));
    assert_eq!((found.len(), found[0].range.start.line), (1, 9));
}

const SHAPES: &str = "public interface Shape {\n    area(scale as int) as int;\n}\n\
    public virtual class Base {\n    public this() {}\n    public size() as int { return 1; }\n\
    \x20   public size(scale as int) as int { return scale; }\n}\n\
    public function shared(a as int) as int { return a; }\n";

const SQUARES: &str = "public class Square : Base {\n    public this() { super(); }\n\
    \x20   public override size() as int { return 2; }\n\
    \x20   public implements Shape {\n        area(scale as int) as int { return scale * this.size(); }\n    }\n}\n\
    val square = new Square();\nprintln(\"\" + square.area(2) + square.size() + square.size(5) + new Base().size());\n\
    println(\"\" + shared(shared(1)));\nprintln(<item:minecraft:stick>.commandString);\n";

fn shapes() -> (MockHost, ZenScript) {
    let mock = MockHost::install();
    mock.set_project_root(Some("/pack"));
    for (name, content) in FILES {
        mock.add_file(&format!("/pack/scripts/.probe/{name}"), content);
    }
    mock.add_file("/pack/scripts/a.zs", SHAPES);
    mock.add_file("/pack/scripts/b.zs", SQUARES);
    (mock, ZenScript::default())
}

#[test]
fn indexes_usages() {
    let (_mock, mut plugin) = shapes();
    let mut all = Vec::new();
    let mut markers = Vec::new();
    for (path, text) in [("/pack/scripts/a.zs", SHAPES), ("/pack/scripts/b.zs", SQUARES)] {
        let doc = indexing::Document { path: path.into(), text: text.into(), symbols: Vec::new() };
        let edges = plugin.index(&doc);
        for (list, is_definition) in [(edges.definitions, true), (edges.references, false)] {
            all.extend(list.into_iter().map(|anchor| (anchor.key, is_definition, path, anchor.range)));
        }
        markers.extend(edges.markers.into_iter().map(|anchor| (anchor.key, path, anchor.range.start.line)));
    }
    let count = |key: &str, is_definition| all.iter().filter(|item| item.0 == key && item.1 == is_definition).count();
    assert_eq!((count("class:Shape", true), count("class:Shape", false)), (1, 1));
    assert_eq!((count("class:Base", true), count("class:Base", false)), (1, 2));
    assert_eq!((count("function:.shared()/0", true), count("function:.shared()/0", false)), (1, 2));
    // The call through the base class and the name of the override.
    assert_eq!((count("member:Base.size()/0", true), count("member:Base.size()/0", false)), (1, 2));
    assert_eq!((count("member:Base.size()/1", true), count("member:Base.size()/1", false)), (1, 1));
    assert_eq!((count("member:Square.size()/0", true), count("member:Square.size()/0", false)), (1, 2));
    assert_eq!((count("member:Square.area()/0", true), count("member:Square.area()/0", false)), (1, 1));
    assert_eq!(count("bracket:item:minecraft:stick", false), 1);
    // Every arrow down has a place to go to, and the one up is at the override.
    assert!(markers.contains(&("implementations:member:Shape.area()/0".into(), "/pack/scripts/a.zs", 1)), "{markers:?}");
    assert!(markers.contains(&("member:Base.size()/0".into(), "/pack/scripts/b.zs", 2)), "{markers:?}");
    assert_eq!(count("implementations:member:Shape.area()/0", true), 1);
    assert_eq!(count("implementations:class:Shape", true), 1);
}

#[test]
fn renames_overrides_together() {
    let (_mock, mut plugin) = shapes();
    let applied = |edits: Vec<(String, Vec<openidea_plugin::TextEdit>)>| {
        let mut texts = [SHAPES.to_owned(), SQUARES.to_owned()];
        for (path, mut edits) in edits {
            let text = &mut texts[usize::from(path.ends_with("b.zs"))];
            edits.sort_by_key(|edit| std::cmp::Reverse((edit.range.start.line, edit.range.start.character)));
            for edit in edits {
                let range = text::offset(text, edit.range.start).unwrap()..text::offset(text, edit.range.end).unwrap();
                text.replace_range(range, &edit.text);
            }
        }
        texts
    };
    let (a, b) = (document("/pack/scripts/a.zs", SHAPES), document("/pack/scripts/b.zs", SQUARES));

    let [first, second] = applied(plugin.rename(&a, at(SHAPES, "size()"), "length").unwrap());
    assert!(first.contains("length() as int") && first.contains("size(scale as int)"), "{first}");
    assert_eq!((second.matches("length").count(), second.matches("size").count()), (4, 1), "{second}");
    let [first, second] = applied(plugin.rename(&b, at(SQUARES, "area(2)"), "surface").unwrap());
    assert_eq!((first.matches("surface").count(), second.matches("surface").count()), (1, 2));
    let [_, second] = applied(plugin.rename(&b, at(SQUARES, "square.area"), "s").unwrap());
    assert!(second.contains("val s = new Square();") && second.contains("s.area(2) + s.size()"), "{second}");

    assert!(plugin.rename(&b, at(SQUARES, "square.area"), "class").is_err());
    assert!(plugin.rename(&b, at(SQUARES, "commandString"), "command").is_err());
    assert!(plugin.prepare_rename(&b, at(SQUARES, "shared(1)")).is_some());
}

#[test]
fn hints_parameters_of_constructors_with_type_arguments() {
    let source = "import stdlib.List;\nval a = new List<int>();\nval b = new int[](3, 1);\n";
    let (_mock, mut plugin) = shapes();
    let doc = document("/pack/scripts/c.zs", source);
    let _ = plugin.engine.projects.loaded(&doc.path);
    let help = plugin.signature_help(&doc, at(source, "();\nval b")).unwrap();
    assert_eq!(help.signatures[0].label, "List<int>()");
    let help = plugin.signature_help(&doc, at(source, "3, 1")).unwrap();
    assert_eq!((help.signatures.len(), help.signatures[1].label.as_str()), (3, "int[](size as usize, value as int)"));
}

#[test]
fn shows_icons_and_replaces_items() {
    let source = "// <item:minecraft:dirt>\nclass A { f() as void {} }\nval ы = \"я\"; val a = <item:minecraft:stick>;\n\
        val b = <blockstate:minecraft:wall_torch:facing=north>;\n";
    let (mock, mut plugin) = shapes();
    let mock = mock.with_capabilities(&["project.read", "editor.read", "editor.write"]);
    let index = r#"{"format":1,"source":"","icons":{"minecraft:stick":[0,2,6],"minecraft:torch":[0,8,5]},
        "blocks":{"minecraft:wall_torch":"minecraft:torch"}}"#;
    mock.add_file("/pack/scripts/.probe/icons.json", index);
    mock.add_file_bytes("/pack/scripts/.probe/icons-0.bin", b"xx\x89PNG12\x89PNG3");
    let path = "/pack/scripts/main.zs";
    mock.add_file(path, source);
    mock.open_editor(path, "zenscript", source, &[(2, 30, 2, 30)]);
    let doc = document(path, source);
    plugin.diagnostics(&doc);
    let load = mock.fire_timer(crate::LOAD_TIMER).unwrap();
    plugin.handle_events(&[load], &mock.invocation());
    assert!(mock.project_notifications().is_empty(), "{:?}", mock.project_notifications());

    let send = |plugin: &mut ZenScript, view: &str, message: serde_json::Value| {
        plugin.handle(view, ViewEvent::Message(message.to_string()), &mock.invocation()).unwrap();
        let (view, answer) = mock.view_messages().pop().unwrap();
        (view, serde_json::from_str::<serde_json::Value>(&answer).unwrap())
    };
    let (view, answer) = send(&mut plugin, "icons", json!({"type": "scan", "path": path, "text": source}));
    assert_eq!((view.as_str(), &answer["lenses"]), ("icons", &json!([{"line": 1, "likely": true}])));
    assert_eq!(answer["marks"], json!([
        {"id": "minecraft:stick", "kind": "item", "name": "Stick", "line": 2, "from": 21, "to": 43},
        {"id": "minecraft:wall_torch", "kind": "blockstate", "name": null, "line": 3, "from": 8, "to": 54},
    ]));
    let ids = json!(["minecraft:stick", "minecraft:wall_torch", "minecraft:dirt"]);
    let (_, answer) = send(&mut plugin, "icons", json!({"type": "icons", "path": path, "ids": ids}));
    assert_eq!(answer["icons"], json!({
        "minecraft:stick": "iVBORzEy", "minecraft:wall_torch": "iVBORzM=", "minecraft:dirt": null,
    }));

    let hover = plugin.hover(&doc, at(source, "<item:minecraft:stick")).unwrap().markdown;
    assert!(hover.starts_with("![minecraft:stick](data:image/png;base64,iVBORzEy)\n\n"), "{hover}");
    let list = CompletionResolveProvider::completion(&mut plugin, &doc, at(source, "stick>"), None);
    let item = list.items.into_iter().find(|item| item.item.label == "minecraft:stick").unwrap();
    let item = plugin.resolve(&doc, item).unwrap();
    assert!(item.documentation.unwrap().contains("iVBORzEy"));

    // The picture is clicked.
    send(&mut plugin, "icons", json!({"type": "choose", "path": path, "line": 3, "from": 8, "to": 54}));
    assert_eq!(mock.revealed_views(), ["picker"]);
    let (view, answer) = send(&mut plugin, "picker", json!({"type": "ready"}));
    assert_eq!((view.as_str(), &answer["current"], &answer["hasIcons"]), ("picker", &json!("minecraft:wall_torch"), &json!(true)));
    send(&mut plugin, "picker", json!({"type": "select", "id": "minecraft:chest"}));
    assert!(mock.editor_text().contains("val b = <blockstate:minecraft:chest>;"), "{}", mock.editor_text());

    // The command replaces the item at the caret, and inserts one where there is none.
    plugin.run_command("choose-item", &mock.invocation(), None).unwrap();
    let (_, answer) = send(&mut plugin, "picker", json!({"type": "ready"}));
    assert_eq!(answer["current"], "minecraft:stick");
    assert!(answer["items"].as_array().unwrap().contains(&json!(["minecraft:stick", "Stick"])));
    send(&mut plugin, "picker", json!({"type": "select", "id": "minecraft:stone"}));
    assert!(mock.editor_text().contains("val a = <item:minecraft:stone>;"));
    mock.open_editor(path, "zenscript", "val c = ;", &[(0, 8, 0, 8)]);
    plugin.run_command("choose-item", &mock.invocation(), None).unwrap();
    send(&mut plugin, "picker", json!({"type": "select", "id": "minecraft:stone"}));
    assert_eq!(mock.editor_text(), "val c = <item:minecraft:stone>;");

    // Nothing is overwritten if the script has changed meanwhile.
    mock.open_editor(path, "zenscript", "val c = <item:minecraft:stone>;", &[(0, 9, 0, 9)]);
    plugin.run_command("choose-item", &mock.invocation(), None).unwrap();
    mock.open_editor(path, "zenscript", "val changed = <item:minecraft:stone>;", &[(0, 9, 0, 9)]);
    send(&mut plugin, "picker", json!({"type": "select", "id": "minecraft:stick"}));
    assert_eq!(mock.editor_text(), "val changed = <item:minecraft:stone>;");
    assert_eq!(mock.project_notifications().len(), 1);
}

#[test]
fn finds_usages_from_sources() {
    let mock = MockHost::install();
    mock.set_project_root(Some("/pack"));
    for (name, content) in FILES {
        mock.add_file(&format!("/pack/scripts/.probe/{name}"), content);
    }
    let main = "import crafttweaker.api.item.IItemStack;\nimport stdlib.List;\n\
        val a as IItemStack = <item:minecraft:stick>;\nval b = a.withDamage(5);\nprintln(a.withDamage(6).commandString);\n\
        val l = new List<string>();\nl.add(\"a\");\nprintln(\"b\".trim());\n";
    let other = "import crafttweaker.api.item.IItemStack;\nimport stdlib.Comparable;\n\
        public class Mine {\n\tpublic this() {}\n\tpublic implements Comparable<Mine> {\n\
        \t\tcompareTo(other as Mine) as int { return 0; }\n\t}\n}\n\
        public function f(a as IItemStack) as void { }\n";
    mock.add_file("/pack/scripts/main.zs", main);
    mock.add_file("/pack/scripts/other.zs", other);
    let doc = document("/pack/scripts/main.zs", main);
    let mut plugin = ZenScript::default();
    plugin.diagnostics(&doc);
    let load = mock.fire_timer(crate::LOAD_TIMER).unwrap();
    plugin.handle_events(&[load], &mock.invocation());

    let open = |plugin: &mut ZenScript, path: &str, text: &str, part: &str| {
        let found = plugin.definition(&document(path, text), at(text, part));
        let page = openidea_plugin::host::fs::read_file(&found[0].path).unwrap();
        (document(&found[0].path, &page), found[0].range.start)
    };
    let places = |found: Vec<openidea_plugin::Location>| -> Vec<(String, u32)> {
        found.into_iter().map(|place| (place.path.rsplit('/').next().unwrap().to_owned(), place.range.start.line)).collect()
    };
    let place = |name: &str, line| (name.to_owned(), line);

    // An import is no usage.
    let (page, start) = open(&mut plugin, "/pack/scripts/main.zs", main, "IItemStack =");
    let mut found = places(plugin.definition(&page, start));
    found.sort();
    assert_eq!(found, [place("main.zs", 2), place("other.zs", 8)]);
    let (page, start) = open(&mut plugin, "/pack/scripts/main.zs", main, "withDamage");
    assert_eq!(places(plugin.definition(&page, start)), [place("main.zs", 3), place("main.zs", 4)]);
    let markers = plugin.line_markers(&page);
    assert_eq!(markers.iter().filter(|marker| marker.line == start.line).count(), 2, "{markers:?}");
    assert!(markers.iter().any(|marker| marker.tooltip == "Usage in main.zs:4   val b = a.withDamage(5);"), "{markers:?}");
    for (part, line) in [("println", 4), ("trim", 7), ("add(", 6)] {
        let (page, start) = open(&mut plugin, "/pack/scripts/main.zs", main, part);
        assert!(places(plugin.definition(&page, start)).contains(&place("main.zs", line)), "{part}");
    }

    let (page, start) = open(&mut plugin, "/pack/scripts/other.zs", other, "Comparable<");
    assert_eq!(places(plugin.definition(&page, start)), [place("other.zs", 4)]);
    assert!(places(plugin.implementation(&page, start)).contains(&place("other.zs", 2)));
    let method = at(&page.text, "compareTo(");
    assert!(places(plugin.implementation(&page, method)).contains(&place("other.zs", 5)));
    let markers = plugin.line_markers(&page);
    let inheritors: Vec<_> = markers.iter().filter(|marker| marker.tooltip.starts_with("Inheritor")).collect();
    assert_eq!(inheritors.len(), 2, "{markers:?}");
    assert!(plugin.line_markers(&doc).is_empty());

    // Classes of the game extend each other as well.
    let (page, _) = open(&mut plugin, "/pack/scripts/main.zs", main, "IItemStack =");
    let base = at(&page.text, "IIngredient,");
    let found = plugin.definition(&page, base);
    let text = openidea_plugin::host::fs::read_file(&found[0].path).unwrap();
    let page = document(&found[0].path, &text);
    let inheritors = places(plugin.implementation(&page, found[0].range.start));
    assert!(inheritors.iter().any(|(name, _)| name == "crafttweaker.api.item.IItemStack.zs"), "{inheritors:?}");
    let markers = plugin.line_markers(&page);
    let marker = markers.iter().find(|marker| marker.tooltip.starts_with("Inheritor in crafttweaker.api.item.IItemStack.zs"));
    let target = marker.unwrap_or_else(|| panic!("{markers:?}")).target.clone().unwrap();
    let text = openidea_plugin::host::fs::read_file(&target.path).unwrap();
    assert!(text[text::offset(&text, target.range.start).unwrap()..].starts_with("IItemStack"));

    // The command works at the declaration and at a use of it.
    let (source, start) = open(&mut plugin, "/pack/scripts/main.zs", main, "withDamage");
    for (path, text, at) in [(&source.path, source.text.as_str(), start), (&doc.path, main, at(main, "withDamage(6"))] {
        mock.open_editor(path, "zenscript", text, &[(at.line, at.character, at.line, at.character)]);
        mock.answer_next_prompt(Some(&["1"]));
        plugin.run_command("show-usages", &mock.invocation(), None).unwrap();
        assert_eq!(mock.opened_locations().pop(), Some(("/pack/scripts/main.zs".into(), 4, 10)));
    }
    assert_eq!(mock.opened_locations().len(), 2);
}

/// Opens the script in a project with the files, and gives its first problems and the plugin.
fn opened(mock: &MockHost, files: &[(&str, &str)], source: &str) -> (ZenScript, Document, Vec<String>) {
    mock.set_project_root(Some("/pack"));
    for (path, content) in files {
        mock.add_file(path, content);
    }
    mock.add_file("/pack/scripts/main.zs", source);
    let doc = document("/pack/scripts/main.zs", source);
    let mut plugin = ZenScript::default();
    let before = messages(plugin.diagnostics(&doc));
    for timer in [crate::LOAD_TIMER, crate::CHECK_TIMER] {
        let event = mock.fire_timer(timer).unwrap();
        plugin.handle_events(&[event], &mock.invocation());
    }
    (plugin, doc, before)
}

fn messages(problems: Vec<openidea_plugin::Diagnostic>) -> Vec<String> {
    problems.into_iter().map(|problem| problem.message).collect()
}

#[test]
fn selects_the_version_of_a_project() {
    let broken = "zenClass A {}\nval a = 1;\nprint(a);\nclass B {}\n";
    let old_error = "Expected ';'";

    // Without an export the script tells the version, and nobody is asked to install the mod.
    let mock = MockHost::install();
    let (mut plugin, doc, before) = opened(&mock, &[], broken);
    assert_eq!(before, messages(plugin.diagnostics(&doc)));
    assert!(before.iter().all(|message| message == old_error) && !before.is_empty(), "{before:?}");
    assert!(mock.project_notifications().is_empty());
    assert!(mock.diagnostics().get("/pack/scripts/main.zs").is_none_or(Vec::is_empty));
    drop(mock);

    // The export selects 1.21.1, whatever is in the script, and the setting is stronger.
    let export: Vec<(String, &str)> =
        FILES.iter().map(|(name, content)| (format!("/pack/scripts/.probe/{name}"), *content)).collect();
    let files: Vec<(&str, &str)> = export.iter().map(|(name, content)| (name.as_str(), *content)).collect();
    let modern = "public class B { public this() {} }\n<item:a:b>.remove();\n";
    let mock = MockHost::install();
    let (mut plugin, doc, _) = opened(&mock, &files, modern);
    assert!(messages(plugin.diagnostics(&doc)).is_empty());
    assert!(!mock.diagnostics()["/pack/scripts/main.zs"].is_empty());
    drop(mock);

    let mock = MockHost::install();
    mock.set_setting("version", "\"1.12.2\"");
    let (mut plugin, doc, before) = opened(&mock, &files, modern);
    assert!(!before.is_empty());
    assert_eq!(before, messages(plugin.diagnostics(&doc)));
    assert!(mock.diagnostics().get("/pack/scripts/main.zs").is_none_or(Vec::is_empty));
    // The choice is noticed without a restart.
    mock.set_setting("version", "\"auto\"");
    std::thread::sleep(std::time::Duration::from_millis(2100));
    plugin.diagnostics(&doc);
    let event = mock.fire_timer(crate::LOAD_TIMER).unwrap();
    plugin.handle_events(&[event], &mock.invocation());
    assert!(messages(plugin.diagnostics(&doc)).is_empty());
}

#[test]
fn navigates_and_renames_in_the_old_version() {
    let mock = MockHost::install();
    let lib = "zenClass Tool { zenConstructor(a as int) {} }\nglobal SHARED as int = 5;\n";
    let source = "import scripts.lib.Tool;\nval t = Tool(SHARED);\nval own = 1;\nprint(own);\n";
    let (mut plugin, doc, _) = opened(&mock, &[("/pack/scripts/lib.zs", lib)], source);
    let at = |part: &str| text::position(source, source.rfind(part).unwrap());
    for part in ["Tool(", "SHARED"] {
        let found = plugin.definition(&doc, at(part));
        assert_eq!(found.first().map(|place| place.path.as_str()), Some("/pack/scripts/lib.zs"), "{part}");
    }
    assert!(plugin.definition(&doc, at("print")).is_empty());
    let edits = plugin.rename(&doc, at("SHARED"), "COMMON").unwrap();
    assert_eq!(edits.len(), 2, "{edits:?}");
    assert!(plugin.rename(&doc, at("own"), "zenClass").is_err());

    // The colours that the later versions have wrong are sent with the semantic tokens.
    let doc = document("/pack/scripts/main.zs", "zenClass A {}\nval class = 0 to 5;\n");
    let tokens = plugin.semantic_tokens(&doc);
    let keyword = openidea_plugin::semantic_tokens::TokenKind::Keyword;
    assert!(tokens.iter().any(|token| token.range.start == Position::default() && token.kind == keyword), "{tokens:?}");
}

/// The extension for VS Code shows the same page.
#[test]
fn the_chooser_is_the_one_of_the_core() {
    let page = include_str!("../web/picker/index.html").replace('\r', "");
    assert_eq!(page, zenscript_core::PICKER_PAGE.replace('\r', ""));
}
