//! Query returning the greeting to display on the home screen.

use std::sync::Arc;

use cherry_git_domain::Greeting;

use crate::errors::ApplicationError;
use crate::ports::greeting_source::GreetingSource;

/// Retrieves the greeting from a [`GreetingSource`] and validates it.
#[derive(Clone)]
pub struct GetGreeting {
    source: Arc<dyn GreetingSource>,
}

impl GetGreeting {
    /// Creates the query with an injected greeting source.
    #[must_use]
    pub fn new(source: Arc<dyn GreetingSource>) -> Self {
        Self { source }
    }

    /// Executes the query.
    ///
    /// # Errors
    ///
    /// - [`ApplicationError::GreetingSourceUnavailable`] if the source fails.
    /// - [`ApplicationError::InvalidData`] if the text violates domain rules.
    pub fn execute(&self) -> Result<Greeting, ApplicationError> {
        let text = self
            .source
            .greeting_text()
            .map_err(ApplicationError::GreetingSourceUnavailable)?;
        Ok(Greeting::new(text)?)
    }
}

#[cfg(test)]
mod tests {
    use std::error::Error;
    use std::io;

    use cherry_git_domain::DomainError;

    use super::*;

    /// Hand-written fake returning a fixed result.
    struct FakeSource(Result<&'static str, io::ErrorKind>);

    impl GreetingSource for FakeSource {
        fn greeting_text(&self) -> Result<String, Box<dyn Error + Send + Sync>> {
            self.0
                .map(str::to_owned)
                .map_err(|kind| Box::new(io::Error::from(kind)) as _)
        }
    }

    fn query(result: Result<&'static str, io::ErrorKind>) -> GetGreeting {
        GetGreeting::new(Arc::new(FakeSource(result)))
    }

    #[test]
    fn returns_validated_greeting() {
        let greeting = query(Ok(" Hello World! ")).execute().unwrap();
        assert_eq!(greeting.as_str(), "Hello World!");
    }

    #[test]
    fn maps_source_failure_and_preserves_cause() {
        let err = query(Err(io::ErrorKind::NotFound)).execute().unwrap_err();
        assert!(matches!(
            err,
            ApplicationError::GreetingSourceUnavailable(_)
        ));
        assert_eq!(err.to_string(), "greeting source is unavailable");
        let source = err.source().expect("cause preserved");
        assert_eq!(
            source.to_string(),
            io::Error::from(io::ErrorKind::NotFound).to_string()
        );
    }

    #[test]
    fn maps_invalid_text_to_invalid_data() {
        let err = query(Ok("   ")).execute().unwrap_err();
        assert!(matches!(
            err,
            ApplicationError::InvalidData(DomainError::EmptyGreeting)
        ));
        assert_eq!(err.to_string(), "invalid domain data");
    }
}
