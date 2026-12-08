use std::{future::Future, pin::Pin};
use super::types::{SemanticError, SemanticInput};

pub trait SemanticProvider: Send + Sync {
    fn tool_round<'a>(&'a self,_messages:&'a [serde_json::Value],_tools:&'a serde_json::Value)->Pin<Box<dyn Future<Output=Result<serde_json::Value,SemanticError>>+Send+'a>>{
        Box::pin(async{Err(SemanticError::InvalidOutput)})
    }
    fn generate<'a>(&'a self, input: &'a SemanticInput) -> Pin<Box<dyn Future<Output = Result<String, SemanticError>> + Send + 'a>>;
}
