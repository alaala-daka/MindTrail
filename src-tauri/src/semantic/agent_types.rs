use serde::{Serialize, Deserialize};
use std::collections::BTreeMap;

pub type AgentResult<T> = Result<T, &'static str>;

#[derive(Clone, Debug, Deserialize, Serialize, Eq, PartialEq, Hash)]
#[serde(rename_all="camelCase", deny_unknown_fields)]
pub struct TaskKey {
    pub store_id: String,
    pub session_id: String,
}

#[derive(Clone, Debug, Deserialize, Serialize, Eq, PartialEq, Hash)]
#[serde(rename_all="camelCase", deny_unknown_fields)]
pub struct AgentContext {
    pub store_id: String,
    pub session_id: String,
    pub node_id: String,
    pub prefix_seq: u64,
}
impl AgentContext {
    pub fn task(&self) -> TaskKey {
        TaskKey {
            store_id: self.store_id.clone(),
            session_id: self.session_id.clone(),
        }
    }
}
#[derive(Clone, Debug, Deserialize, Serialize, Eq, PartialEq, Ord,
PartialOrd)]
#[serde(rename_all="camelCase", deny_unknown_fields)]
pub struct Location {
    pub path: String,
    pub start_line: u64,
    pub end_line: u64,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(tag="kind", rename_all="snake_case", rename_all_fields="camelCase")]
pub enum Reference {
    Event {
        id: String,
        seq: u64,
        node_id: String,
    },
    Source {
        id: String,
        location: Location,
    },
}
impl Reference {
    pub fn id(&self) -> &str {
        match self { Self::Event { id, .. } | Self::Source { id, .. } => id, }
    }
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct Candidate {
    pub root: String,
    pub seq: u64,
}
#[derive(Clone, Debug, Serialize)]
pub struct Confirmed {
    pub root: String,
    pub revision: String,
}
#[derive(Clone, Debug, Serialize)]
pub struct WorkspaceView {
    pub candidate: Option<Candidate>,
    pub confirmed: Option<Confirmed>,
}
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all="lowercase")]
pub enum Missing { Purpose, Implementation, }
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all="camelCase")]
pub struct Analysis {
    pub id: String,
    pub trigger_seq: u64,
    pub fingerprint: String,
    pub generated_at: u64,
    pub text: String,
    pub references: Vec<Reference>,
    pub updated: bool,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct StoredAnalysis {
    pub analysis: Analysis,
    pub workspace: String,
    pub hashes: BTreeMap<String, String>,
}
#[derive(Debug, Serialize)]
#[serde(rename_all="camelCase")]
pub struct Inspection {
    pub cached: bool,
    pub fingerprint: String,
    pub trigger_seq: u64,
    pub missing: Vec<Missing>,
    pub analyses: Vec<Analysis>,
    pub configured: bool,
    pub workspace: WorkspaceView,
}
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all="lowercase")]
pub enum TurnStatus { Running, Done, Cancelled, Failed, }
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all="camelCase")]
pub struct Turn {
    pub request_id: String,
    pub context: AgentContext,
    pub user: String,
    pub status: TurnStatus,
    pub answer: Option<String>,
    pub references: Vec<Reference>,
    pub error: Option<String>,
}
#[derive(Deserialize)]
#[serde(tag="kind",rename_all="lowercase",deny_unknown_fields)]
pub enum Owner {
    Analysis {
        id: String,
    },
    Turn {
        id: String,
    },
}
#[derive(Serialize)]
#[serde(tag="kind",rename_all="snake_case")]
pub enum OpenReference {
    Event {
        seq: u64,
    },
    Source {
        location: Location,
        text: String,
    },
    SourceChanged,
    WorkspaceRequired,
    Unavailable,
}

pub fn digest(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    format!("{:x}",Sha256::digest(bytes))
}
pub fn opaque_id() -> AgentResult<String> {
    let mut bytes = [0; 16];
    getrandom::fill(&mut bytes).map_err(|_| "busy")?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}
