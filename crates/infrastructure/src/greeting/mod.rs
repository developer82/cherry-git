//! Greeting source adapters.

use std::error::Error;

use cherry_git_application::GreetingSource;

/// Greeting source returning fixed text supplied at construction.
#[derive(Debug, Clone)]
pub struct StaticGreetingSource {
    text: String,
}

impl StaticGreetingSource {
    /// Creates a source that always returns `text`.
    #[must_use]
    pub fn new(text: impl Into<String>) -> Self {
        Self { text: text.into() }
    }
}

impl GreetingSource for StaticGreetingSource {
    fn greeting_text(&self) -> Result<String, Box<dyn Error + Send + Sync>> {
        Ok(self.text.clone())
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use cherry_git_application::GetGreeting;

    use super::*;

    #[test]
    fn returns_configured_text() {
        let source = StaticGreetingSource::new("Hello World!");
        assert_eq!(source.greeting_text().unwrap(), "Hello World!");
    }

    #[test]
    fn integrates_with_get_greeting_query() {
        let query = GetGreeting::new(Arc::new(StaticGreetingSource::new("Hello World!")));
        assert_eq!(query.execute().unwrap().as_str(), "Hello World!");
    }
}
