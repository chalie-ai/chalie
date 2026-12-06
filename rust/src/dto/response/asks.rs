use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
pub struct PermissionAskDataResponse {
    pub action_id: String,
    pub summary: String,
    pub origin: Option<crate::dto::response::policies::PermissionOriginResponse>,
}

#[derive(Debug, Clone, Serialize)]
pub struct HandoffAskDataResponse {
    pub tab_id: String,
    pub reason: String,
    pub origin: Option<crate::dto::response::policies::PermissionOriginResponse>,
}

#[derive(Debug, Clone, Serialize)]
pub struct QuestionAnswerResponse {
    pub label: String,
    pub description: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct QuestionAskDataResponse {
    pub question: String,
    pub answers: Vec<QuestionAnswerResponse>,
    pub multi_select: bool,
    pub origin: Option<crate::dto::response::policies::PermissionOriginResponse>,
}

#[derive(Debug, Clone, Serialize)]
pub struct CodeAskDataResponse {
    pub service: String,
    pub origin: Option<crate::dto::response::policies::PermissionOriginResponse>,
}

#[derive(Debug, Clone, Serialize)]
pub struct OpenAskResponse {
    pub ask_id: String,
    pub kind: String,
    pub data: AskData,
    pub asked_at: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(untagged)]
pub enum AskData {
    Permission(PermissionAskDataResponse),
    Handoff(HandoffAskDataResponse),
    Question(QuestionAskDataResponse),
    Code(CodeAskDataResponse),
}
