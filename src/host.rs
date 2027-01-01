//! OpenIDEA as the program that the analysis runs in.

use openidea_plugin::{Diagnostic, Error, NotificationLevel, host};
use zenscript_core::host::{Host, Project, Stamp};

pub struct OpenIdea;

struct OpenProject(host::Project);

impl Project for OpenProject {
    fn root(&self) -> Result<String, Error> {
        self.0.root()
    }

    fn generation(&self) -> u64 {
        self.0.generation().unwrap_or(0)
    }

    fn stat(&self, path: &str) -> Option<Stamp> {
        self.0.stat(path).ok().map(|stat| (stat.size, stat.modified))
    }

    fn read_file(&self, path: &str) -> Result<String, Error> {
        self.0.read_file(path)
    }

    fn read_bytes(&self, path: &str) -> Result<Vec<u8>, Error> {
        self.0.read_bytes(path)
    }

    fn scripts(&self, limit: u32) -> Vec<String> {
        self.0.find_files("**/*.zs", limit).unwrap_or_default()
    }

    fn notify(&self, level: NotificationLevel, title: &str, text: &str) {
        let _ = self.0.notify(level, title, text, &[]);
    }
}

impl Host for OpenIdea {
    fn project_of(&self, path: &str) -> Option<Box<dyn Project>> {
        Some(Box::new(OpenProject(host::project_of(path)?)))
    }

    fn projects(&self) -> Vec<Box<dyn Project>> {
        let projects = host::projects().unwrap_or_default().into_iter();
        projects.map(|project| Box::new(OpenProject(project)) as Box<dyn Project>).collect()
    }

    fn setting(&self, key: &str) -> Option<String> {
        host::setting_string(key)
    }

    fn schedule(&self, timer: &str, delay_ms: u32) {
        // Without a timer the next check tries again.
        let _ = host::schedule(timer, delay_ms);
    }

    fn publish(&self, path: &str, problems: &[Diagnostic]) {
        let _ = host::publish_diagnostics(path, problems);
    }

    fn source_directory(&self) -> Option<String> {
        host::fs::plugin_dir().ok()
    }

    fn read_source(&self, path: &str) -> Option<String> {
        host::fs::read_file(path).ok()
    }

    fn write_source(&self, path: &str, text: &str) -> bool {
        host::fs::write_file(path, text).is_ok()
    }

    fn icons_changed(&self) {
        crate::icons::reset_panel();
    }
}
