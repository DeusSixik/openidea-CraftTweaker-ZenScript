//! The pages with the pictures of items: the panel beside the code and the chooser.

use openidea_plugin::syntax::SymbolKind;
use openidea_plugin::views::{View, ViewEvent, Viewport, Views};
use openidea_plugin::{Document, Error, Invocation, NotificationLevel, Range, TextEdit, host, text};
use serde::{Deserialize, Serialize};
use serde_json::json;
use zenscript_core::checks::range;
use zenscript_core::dialect::Dialect;
use zenscript_core::highlight;
use zenscript_core::icons::{Mark, item_name, marks};
use zenscript_core::project::{normalize, relative_path};

use crate::ZenScript;

pub const CHOOSE_COMMAND: &str = "choose-item";
/// The ids of the pages in `plugin.toml`.
const PANEL: &str = "icons";
const PICKER: &str = "picker";

/// A line that OpenIDEA may show the number of usages above, which moves everything below.
#[derive(Debug, PartialEq, Serialize)]
struct Lens {
    line: u32,
    /// Whether the number is usually there. Interfaces have only one for their implementations.
    likely: bool,
}

fn lenses(source: &str) -> Vec<Lens> {
    let symbols = highlight::outline(source, Dialect::ZenCode);
    let is_implemented = |name: &str| source.contains(&format!("implements {name}"));
    let mut lenses: Vec<Lens> = symbols
        .iter()
        .filter_map(|symbol| {
            let owner = symbol.parent.map_or(symbol, |parent| &symbols[parent]);
            let likely = match symbol.kind {
                SymbolKind::Variable
                | SymbolKind::Constant
                | SymbolKind::EnumMember
                | SymbolKind::Field
                | SymbolKind::Property => return None,
                SymbolKind::Constructor => false,
                _ => owner.kind != SymbolKind::Interface || is_implemented(&owner.name),
            };
            Some(Lens { line: text::position(source, symbol.name_range.start).line, likely })
        })
        .collect();
    lenses.sort_by_key(|lens| (lens.line, !lens.likely));
    lenses.dedup_by_key(|lens| lens.line);
    lenses
}

/// What is replaced when an item is chosen.
pub struct Choice {
    path: String,
    range: Range,
    old: String,
    kind: String,
    /// The item that is written there now.
    current: Option<String>,
}

impl Choice {
    fn check(&self, document: &Document) -> Result<(), Error> {
        if document.text_in(self.range) == Some(&self.old) { Ok(()) } else { Err(Error::Stale) }
    }
}

/// Messages of the pages.
#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
enum Message {
    /// Asks what to draw beside the script.
    Scan { path: String, text: String },
    Icons { path: String, ids: Vec<String> },
    /// The picture of the bracket at the range was clicked.
    Choose { path: String, line: u32, from: u32, to: u32 },
    /// The chooser was opened.
    Ready,
    Select { id: String },
}

fn post(view: &str, message: &serde_json::Value) -> Result<(), Error> {
    host::post_view_message(view, &message.to_string())
}

/// Tells the panel that the pictures have changed.
pub fn reset_panel() {
    // There is nothing to tell if no panel is open.
    let _ = post(PANEL, &json!({"type": "reset"}));
}

impl ZenScript {
    fn scan(&mut self, path: &str, source: &str) -> Result<(), Error> {
        let state = self.engine.projects.of(path);
        let marks: Vec<_> = marks(source)
            .iter()
            .map(|mark| {
                let range = range(source, mark.span.start, mark.span.end);
                let name = state.and_then(|state| item_name(state, &mark.id));
                json!({
                    "id": mark.id, "kind": mark.kind, "name": name,
                    "line": range.start.line, "from": range.start.character, "to": range.end.character,
                })
            })
            .collect();
        post(PANEL, &json!({"type": "marks", "path": path, "marks": marks, "lenses": lenses(source)}))
    }

    fn send_icons(&mut self, view: &str, path: &str, ids: Vec<String>) -> Result<(), Error> {
        let icons = self.engine.projects.of(path).and_then(|state| state.icons.clone());
        let found: serde_json::Map<_, _> = ids
            .into_iter()
            .map(|id| {
                let png = icons.as_ref().and_then(|icons| icons.png(&id));
                (id, png.into())
            })
            .collect();
        post(view, &json!({"type": "icons", "path": path, "icons": found}))
    }

    fn choose(&mut self, path: &str, range: Range) -> Result<(), Error> {
        let project = host::project_of(path).ok_or("the script is not in a project")?;
        let document = project.document(path)?;
        let old = document.text_in(range).unwrap_or_default().to_owned();
        let mark = Mark::parse(&old, 0);
        if mark.is_none() && !old.is_empty() {
            return Err("the script has changed".into());
        }
        let (kind, current) = mark.map_or(("item".into(), None), |mark| (mark.kind, Some(mark.id)));
        self.choice = Some(Choice { path: path.into(), range, old, kind, current });
        host::reveal_view(PICKER)
    }

    /// Opens the chooser for the item at the caret, or for a new one.
    pub fn choose_at_caret(&mut self, ctx: &Invocation) -> Result<(), Error> {
        let editor = ctx.editor().ok_or("no script is open")?;
        let source = editor.document()?.text;
        let caret = editor.selections()?.first().ok_or("the script has no caret")?.end;
        let offset = text::offset(&source, caret).unwrap_or(0);
        let mark = marks(&source).into_iter().find(|mark| (mark.span.start..=mark.span.end).contains(&offset));
        let range = mark.map_or(Range { start: caret, end: caret }, |mark| range(&source, mark.span.start, mark.span.end));
        self.choose(&editor.path(), range)
    }

    fn send_items(&mut self) -> Result<(), Error> {
        let Some(choice) = &self.choice else { return Ok(()) };
        let state = self.engine.projects.of(&choice.path);
        let values = state.and_then(|state| {
            let list = if choice.kind == "item" { "item" } else { "block" };
            state.library.brackets.get(list).map(|bracket| (state, &bracket.values))
        });
        let items: Vec<_> = values.map_or_else(Vec::new, |(state, values)| {
            values.iter().map(|id| json!([id, item_name(state, id).unwrap_or("")])).collect()
        });
        let has_icons = state.is_some_and(|state| state.icons.is_some());
        let message = json!({
            "type": "items", "path": choice.path, "kind": choice.kind, "current": choice.current,
            "items": items, "hasIcons": has_icons,
        });
        post(PICKER, &message)
    }

    fn select(&mut self, id: &str, ctx: &Invocation) -> Result<(), Error> {
        let Some(choice) = self.choice.take() else { return Ok(()) };
        let project = host::project_of(&choice.path).ok_or("the script is not in a project")?;
        let edits = [TextEdit { range: choice.range, text: format!("<{}:{id}>", choice.kind) }];
        let edit = || {
            // Only a change made by the editor itself can be undone.
            if let Some(editor) = ctx.editor().filter(|editor| normalize(&editor.path()) == normalize(&choice.path)) {
                let document = editor.document()?;
                choice.check(&document)?;
                return editor.apply_edits(document.version, &edits);
            }
            // Full paths are refused here.
            let path = relative_path(&project.root()?, &choice.path).ok_or("the script is not in the project")?;
            let document = project.document(&path)?;
            choice.check(&document)?;
            project.apply_document_edits(&path, document.version, &edits)
        };
        if let Err(error) = edit() {
            let text = match error {
                Error::Stale => "The script has changed meanwhile. Choose the item again.".into(),
                error @ Error::Denied(_) => {
                    format!("{error}. The plugin needs the permission to change the text of editors.")
                }
                error => error.to_string(),
            };
            project.notify(NotificationLevel::Warning, "ZenScript: the item was not inserted", &text, &[])?;
        }
        Ok(())
    }
}

impl Views for ZenScript {
    fn render(&mut self, view: &str, _: Option<Viewport>, _: &Invocation) -> Result<View, Error> {
        Err(format!("the view {view} is a page").into())
    }

    fn handle(&mut self, view: &str, event: ViewEvent, ctx: &Invocation) -> Result<(), Error> {
        let ViewEvent::Message(message) = event else { return Ok(()) };
        match serde_json::from_str(&message).map_err(|error| Error::from(error.to_string()))? {
            Message::Scan { path, text } => self.scan(&path, &text),
            Message::Icons { path, ids } => self.send_icons(view, &path, ids),
            Message::Choose { path, line, from, to } => {
                let at = |character| openidea_plugin::Position { line, character };
                self.choose(&path, Range { start: at(from), end: at(to) })
            }
            Message::Ready => self.send_items(),
            Message::Select { id } => self.select(&id, ctx),
        }
    }
}
