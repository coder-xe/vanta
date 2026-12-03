use serde::{Deserialize, Serialize};

use super::dto::CollarDto;

#[derive(Debug, Clone, Serialize, Deserialize, vanta::Entity)]
#[seaorm(table_name = "cats", primary_key = "id")]
pub struct Cat {
    pub id: u64,
    pub name: String,
    pub age: i32,
    pub breed: String,
    pub owner_email: Option<String>,
    pub tags: Vec<String>,
    pub collar: Option<CollarDto>,
}
