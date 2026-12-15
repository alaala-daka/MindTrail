use std::{future::Future, pin::Pin, time::Duration};
use super::types::{SemanticError, SemanticInput};

pub trait SemanticProvider: Send + Sync {
    fn text_round<'a>(&'a self, messages: &'a [serde_json::Value])
        -> Pin<Box<dyn Future<Output=Result<serde_json::Value,SemanticError>>+Send+'a>> {
        Box::pin(async move { self.tool_round(messages, &serde_json::json!([])).await })
    }
    fn tool_timeout(&self) -> Duration { Duration::from_secs(60) }

    fn tool_round<'a>(&'a self,_messages:&'a [serde_json::Value],_tools:&'a serde_json::Value)->Pin<Box<dyn Future<Output=Result<serde_json::Value,SemanticError>>+Send+'a>>{
        Box::pin(async{Err(SemanticError::InvalidOutput)})
    }
    fn generate<'a>(&'a self, input: &'a SemanticInput) -> Pin<Box<dyn Future<Output = Result<String, SemanticError>> + Send + 'a>>;
}
