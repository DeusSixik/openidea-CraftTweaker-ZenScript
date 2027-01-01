//! ZenScript (CraftTweaker) for OpenIDEA.

mod host;
mod icons;
#[cfg(test)]
mod tests;

use std::rc::Rc;

use openidea_plugin::diagnostics::DiagnosticsProvider;
use openidea_plugin::hover::{Hover, HoverProvider};
use openidea_plugin::indexing::{self, DocumentIndexer, Edges};
use openidea_plugin::inlay_hints::{InlayHint, InlayHints};
use openidea_plugin::language_features::{self, DocumentLink, LanguageFeatures, SignatureHelp};
use openidea_plugin::providers::{
    CodeAction, CompletionItem, CompletionList, CompletionResolveProvider, Document, LineMarker, PrepareRename,
    Providers, RenameProvider, ResolvableCompletionItem, ResolvableCompletionList,
};
use openidea_plugin::semantic_tokens::{SemanticToken, SemanticTokens};
use openidea_plugin::syntax::{Fold, Symbol, SyntaxProvider, Token};
use openidea_plugin::{
    Diagnostic, Error, Event, Invocation, Location, Plugin, Position, Range, TextEdit, register_plugin, text,
};
use zenscript_core::engine::{CHECK_TIMER, Engine};
use zenscript_core::project::LOAD_TIMER;
use zenscript_core::{highlight, sources};

const SHOW_USAGES_COMMAND: &str = "show-usages";

struct ZenScript {
    engine: Engine,
    /// What the open chooser of items is for.
    choice: Option<icons::Choice>,
}

impl Default for ZenScript {
    fn default() -> Self {
        zenscript_core::host::install(Rc::new(host::OpenIdea));
        Self { engine: Engine::default(), choice: None }
    }
}

impl ZenScript {
    /// Lists usages and inheritors of the name at the caret, in a source or in a script.
    fn show_usages(&mut self, ctx: &Invocation) -> Result<(), Error> {
        let editor = ctx.editor().ok_or("no script is open")?;
        let caret = editor.selections()?.first().ok_or("the script has no caret")?.end;
        let (path, text) = (editor.path(), editor.document()?.text);
        self.engine.projects.loaded(&path);

        let doc = Document { path: path.clone(), language: "zenscript".into(), version: 0, text };
        let own = text::offset(&doc.text, caret).filter(|offset| {
            let usages = self.engine.source_usages(&doc.path, &doc.text);
            usages.is_some_and(|usages| usages.at(*offset).is_some())
        });
        let (declared, text, offset) = match own {
            Some(offset) => (doc.path.clone(), doc.text.clone(), offset),
            None => {
                let (context, offset) = self.engine.context_at(&doc, caret).ok_or("nothing is at the caret")?;
                let place = context.definition(&doc.path, offset).ok_or("nothing with usages is at the caret")?;
                let text = place.text.ok_or("this is declared in the scripts, and Find Usages of the editor finds it")?;
                let directory = sources::directory().ok_or("the directory of the plugin is unknown")?;
                let source = format!("{directory}{}.zs", sources::file_name(&place.path));
                self.engine.projects.add_source(&source, &doc.path);
                (source, text, place.span.start)
            }
        };
        let usages = self.engine.source_usages(&declared, &text).ok_or("the source is outdated, open it again")?;
        let name = usages.at(offset).ok_or("nothing with usages is at the caret")?;
        let title = &text[name.span.clone()];

        let places: Vec<_> = name.inheritors.iter().map(|place| ("inheritor", place))
            .chain(name.usages.iter().map(|place| ("usage", place)))
            .collect();
        if places.is_empty() {
            let message = format!("Nothing uses or extends '{title}'");
            openidea_plugin::host::notify(openidea_plugin::NotificationLevel::Info, "ZenScript", &message);
            return Ok(());
        }
        let items: Vec<openidea_plugin::PickItem> = places
            .iter()
            .enumerate()
            .map(|(i, (kind, place))| {
                let item = openidea_plugin::PickItem::new(&i.to_string(), &place.code);
                item.description(&format!("{kind}, {}", place.title()))
            })
            .collect();
        let chosen = openidea_plugin::host::pick_at(&format!("Usages of '{title}'"), &path, caret.line, &items)?;
        let Some((_, place)) = chosen.and_then(|key| places.get(key.parse::<usize>().ok()?)) else { return Ok(()) };
        let start = place.location.range.start;
        openidea_plugin::host::open_location(&place.location.path, start.line, start.character)
    }
}

impl Plugin for ZenScript {
    fn run_command(&mut self, id: &str, ctx: &Invocation, _: Option<&str>) -> Result<Option<String>, Error> {
        if id == icons::CHOOSE_COMMAND {
            return self.choose_at_caret(ctx).map(|()| None);
        }
        if id == SHOW_USAGES_COMMAND {
            return self.show_usages(ctx).map(|()| None);
        }
        Err(format!("unknown command {id}").into())
    }

    fn handle_events(&mut self, events: &[Event], _: &Invocation) {
        let fired = |timer: &str| events.iter().any(|event| matches!(event, Event::Timer(id) if id == timer));
        // The names are checked after loading as well.
        if let Some(timer) = [LOAD_TIMER, CHECK_TIMER].into_iter().find(|timer| fired(timer)) {
            self.engine.on_timer(timer);
        }
    }
}

impl SyntaxProvider for ZenScript {
    fn highlights(&mut self, _: &str, text: &str) -> Vec<Token> {
        highlight::highlights(text, self.engine.projects.dialect_of(text))
    }

    fn outline(&mut self, _: &str, text: &str) -> Vec<Symbol> {
        highlight::outline(text, self.engine.projects.dialect_of(text))
    }

    fn folding(&mut self, _: &str, text: &str) -> Vec<Fold> {
        highlight::folding(text, self.engine.projects.dialect_of(text))
    }
}

impl Providers for ZenScript {
    fn completion(&mut self, doc: &Document, at: Position, _: Option<&str>) -> Vec<CompletionItem> {
        self.engine.completion(doc, at).items
    }

    fn completion_list(&mut self, doc: &Document, at: Position, _: Option<&str>) -> CompletionList {
        self.engine.completion(doc, at)
    }

    fn code_actions(&mut self, doc: &Document, selection: Range) -> Vec<CodeAction> {
        self.engine.code_actions(doc, selection)
    }

    fn line_markers(&mut self, doc: &Document) -> Vec<LineMarker> {
        self.engine.line_markers(doc)
    }

    fn definition(&mut self, doc: &Document, at: Position) -> Vec<Location> {
        self.engine.definition(doc, at)
    }
}

impl CompletionResolveProvider for ZenScript {
    fn completion(&mut self, doc: &Document, at: Position, _: Option<&str>) -> ResolvableCompletionList {
        self.engine.resolvable_completion(doc, at)
    }

    fn resolve(&mut self, doc: &Document, found: ResolvableCompletionItem) -> Result<CompletionItem, Error> {
        self.engine.resolve(doc, found)
    }
}

impl HoverProvider for ZenScript {
    fn hover(&mut self, doc: &Document, at: Position) -> Option<Hover> {
        self.engine.hover(doc, at)
    }
}

impl DiagnosticsProvider for ZenScript {
    fn diagnostics(&mut self, doc: &Document) -> Vec<Diagnostic> {
        self.engine.diagnostics(doc)
    }
}

impl SemanticTokens for ZenScript {
    fn semantic_tokens(&mut self, doc: &Document) -> Vec<SemanticToken> {
        self.engine.semantic_tokens(doc)
    }
}

impl InlayHints for ZenScript {
    fn inlay_hints(&mut self, doc: &Document, visible: Range) -> Vec<InlayHint> {
        self.engine.inlay_hints(doc, visible)
    }
}

impl LanguageFeatures for ZenScript {
    fn signature_help(&mut self, doc: &Document, at: Position) -> Option<SignatureHelp> {
        self.engine.signature_help(doc, at)
    }

    fn document_highlights(&mut self, doc: &Document, at: Position) -> Vec<language_features::Highlight> {
        self.engine.document_highlights(doc, at)
    }

    fn type_definition(&mut self, doc: &Document, at: Position) -> Vec<Location> {
        self.engine.type_definition(doc, at)
    }

    fn implementation(&mut self, doc: &Document, at: Position) -> Vec<Location> {
        self.engine.implementation(doc, at)
    }

    fn document_links(&mut self, doc: &Document) -> Vec<DocumentLink> {
        self.engine.document_links(doc)
    }
}

impl DocumentIndexer for ZenScript {
    fn index(&mut self, doc: &indexing::Document) -> Edges {
        self.engine.index(doc)
    }
}

impl RenameProvider for ZenScript {
    fn prepare_rename(&mut self, doc: &Document, at: Position) -> Option<PrepareRename> {
        self.engine.prepare_rename(doc, at)
    }

    fn rename(&mut self, doc: &Document, at: Position, name: &str) -> Result<Vec<(String, Vec<TextEdit>)>, Error> {
        self.engine.rename(doc, at, name)
    }
}

register_plugin!(
    ZenScript, syntax, providers, completion_resolve, views, hover, diagnostics, semantic_tokens, inlay_hints, language_features,
    indexing, rename
);
