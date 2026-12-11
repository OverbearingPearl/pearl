//! provider --- one interface, not one adapter per API.
//!
//! Every backend speaks the same trait. The first implementation is
//! OpenAI-compatible (DeepSeek); a new provider is a new wire under the same
//! interface, not a new shape the loop has to learn.

use thiserror::Error;

use crate::types::{Completion, CompletionRequest};

#[derive(Debug, Error)]
pub enum ProviderError {
    #[error("transport: {0}")]
    Transport(String),
    #[error("the response had no usable choice")]
    EmptyResponse,
    #[error("decode: {0}")]
    Decode(String),
    /// The endpoint answered, and the answer was no. Its own words are kept:
    /// "the response had no usable choice" is true of a refusal and tells the
    /// human nothing about what to change.
    #[error("refused ({status}): {message}")]
    Refused { status: u16, message: String },
}

/// A model backend. The loop calls `complete`; it does not know which wire is
/// underneath. Async by trait so a mock can stand in for the network in tests.
pub trait Provider {
    fn complete(
        &self,
        request: CompletionRequest,
    ) -> impl std::future::Future<Output = Result<Completion, ProviderError>> + Send;
}

/// A shared provider is still one provider. Several work lines ask the same
/// endpoint through one handle, so a launch can fork its runner without
/// cloning credentials or choosing a second model.
impl<P: Provider + ?Sized> Provider for std::sync::Arc<P> {
    fn complete(
        &self,
        request: CompletionRequest,
    ) -> impl std::future::Future<Output = Result<Completion, ProviderError>> + Send {
        self.as_ref().complete(request)
    }
}
