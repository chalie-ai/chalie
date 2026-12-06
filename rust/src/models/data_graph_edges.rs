use laravel::model::model;
use laravel::time::Timestamp;

#[model(table = "data_graph_edges")]
pub struct DataGraphEdge {
    pub id: i64,
    pub from_id: i64,
    pub to_id: i64,
    #[default]
    pub edge_type: String,
    #[default]
    pub strength: f64,
    pub created_at: Timestamp,
    pub last_accessed_at: Option<Timestamp>,
}
