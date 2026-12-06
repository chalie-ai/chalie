use serde::Deserialize;

#[derive(Debug, Clone)]
#[laravel::input]
#[validate(anyone)]
pub struct AskReplyRequest {
    pub value: Option<serde_json::Value>,
}

#[derive(Debug, Clone)]
#[laravel::input]
#[validate(anyone)]
pub struct QuestionReply {
    pub labels: Vec<String>,
    pub other: Option<String>,
}

#[derive(Debug, Clone)]
#[laravel::input]
#[validate(anyone)]
pub struct CodeReply {
    #[validate(required)]
    pub code: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
pub enum AskReplyValue {
    Allowed(bool),
    Question(QuestionReply),
    Code(CodeReply),
}
