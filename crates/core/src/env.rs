//! Environment variables, held as a value so that path rules can be
//! evaluated against an arbitrary environment in tests.

use std::collections::HashMap;
use std::path::PathBuf;

#[derive(Clone, Debug, Default)]
pub struct Env {
    vars: HashMap<String, String>,
}

impl Env {
    /// The environment of the running process.
    pub fn from_process() -> Env {
        // Variables that are not valid Unicode are left out instead of
        // aborting, which `std::env::vars` would do.
        Env::from_pairs(std::env::vars_os().filter_map(|(key, value)| Some((key.into_string().ok()?, value.into_string().ok()?))))
    }

    /// Variable names are compared without regard to case, as on Windows.
    pub fn from_pairs<K: Into<String>, V: Into<String>>(pairs: impl IntoIterator<Item = (K, V)>) -> Env {
        Env {
            vars: pairs.into_iter().map(|(key, value)| (key.into().to_uppercase(), value.into())).collect(),
        }
    }

    pub fn get(&self, name: &str) -> Option<&str> {
        self.vars.get(&name.to_uppercase()).map(String::as_str).filter(|value| !value.is_empty())
    }

    pub fn path(&self, name: &str) -> Option<PathBuf> {
        self.get(name).map(PathBuf::from)
    }

    /// Replaces every `%NAME%` in `pattern`. Returns `None` when a variable
    /// is missing, so that a pattern never silently expands to a shorter,
    /// broader path.
    pub fn expand(&self, pattern: &str) -> Option<String> {
        let mut out = String::new();
        let mut rest = pattern;
        while let Some(start) = rest.find('%') {
            let end = rest[start + 1..].find('%')? + start + 1;
            out.push_str(&rest[..start]);
            out.push_str(self.get(&rest[start + 1..end])?);
            rest = &rest[end + 1..];
        }
        out.push_str(rest);
        Some(out)
    }
}

#[cfg(test)]
mod tests {
    use super::Env;

    #[test]
    fn variables_are_expanded_and_missing_ones_reject_the_pattern() {
        let env = Env::from_pairs([("LocalAppData", "C:/Users/me/AppData/Local"), ("EMPTY", "")]);
        assert_eq!(env.expand("%LOCALAPPDATA%/Temp").as_deref(), Some("C:/Users/me/AppData/Local/Temp"));
        assert_eq!(env.expand("%localappdata%/a/%LOCALAPPDATA%").as_deref(), Some("C:/Users/me/AppData/Local/a/C:/Users/me/AppData/Local"));
        assert_eq!(env.expand("plain").as_deref(), Some("plain"));
        assert_eq!(env.expand("%MISSING%/Temp"), None);
        assert_eq!(env.expand("%EMPTY%/Temp"), None);
        assert_eq!(env.expand("%LOCALAPPDATA/Temp"), None);
    }
}
