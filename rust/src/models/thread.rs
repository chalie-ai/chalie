use laravel::model::model;

#[model(table = "threads")]
pub struct Thread {
    pub id: i64,
    pub channel: String,
    pub turn_id: i64,
    pub summary: Option<String>,
    pub provider_id: Option<i64>,
    #[default]
    pub thinking_level: String,
    #[default]
    pub archived: bool,
    pub project_id: Option<i64>,
    pub read_row_id: Option<i64>,
}
