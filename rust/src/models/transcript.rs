use laravel::model::model;
use laravel::time::Timestamp;

#[model(table = "transcript")]
pub struct Transcript {
    pub id: i64,
    pub channel: String,
    pub role: String,
    pub content: String,
    pub tool_call_id: Option<String>,
    pub tool_name: Option<String>,
    #[default]
    pub internal: Option<bool>,
    pub deliberation_score: Option<f64>,
    pub created_at: Timestamp,
    #[default]
    pub xml_migrated: bool,
    pub location_lat: Option<f64>,
    pub location_lon: Option<f64>,
    pub location_name: Option<String>,
    pub turn_id: Option<i64>,
    #[default]
    pub settled: bool,
    #[default]
    pub joined: bool,
    pub thread_id: Option<i64>,
}
