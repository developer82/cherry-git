//! Home screen presenter.

use cherry_git_application::ApplicationError;
use cherry_git_domain::Greeting;

use crate::view_models::HomeViewModel;

/// Maps the result of the greeting query to the home view model.
///
/// Errors are logged with full context; the UI only receives
/// [`HomeViewModel::Failed`] so internal details are never shown to users.
#[must_use]
pub fn present_greeting(result: Result<Greeting, ApplicationError>) -> HomeViewModel {
    match result {
        Ok(greeting) => HomeViewModel::Ready {
            greeting: greeting.as_str().to_owned(),
        },
        Err(error) => {
            tracing::error!(
                error = &error as &dyn std::error::Error,
                "failed to load greeting"
            );
            HomeViewModel::Failed
        }
    }
}

#[cfg(test)]
mod tests {
    use cherry_git_domain::DomainError;

    use super::*;

    #[test]
    fn success_maps_to_ready_with_text() {
        let greeting = Greeting::new("Hello World!").unwrap();
        assert_eq!(
            present_greeting(Ok(greeting)),
            HomeViewModel::Ready {
                greeting: "Hello World!".to_owned()
            }
        );
    }

    #[test]
    fn domain_error_maps_to_failed() {
        let result = Err(ApplicationError::InvalidData(DomainError::EmptyGreeting));
        assert_eq!(present_greeting(result), HomeViewModel::Failed);
    }

    #[test]
    fn source_error_maps_to_failed() {
        let cause = std::io::Error::other("boom");
        let result = Err(ApplicationError::GreetingSourceUnavailable(Box::new(cause)));
        assert_eq!(present_greeting(result), HomeViewModel::Failed);
    }

    #[test]
    fn default_view_model_is_loading() {
        assert_eq!(HomeViewModel::default(), HomeViewModel::Loading);
    }
}
