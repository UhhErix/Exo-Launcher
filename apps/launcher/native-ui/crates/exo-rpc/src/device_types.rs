use serde::Deserialize;

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ControllerStateEvent {
    pub id: String,
    pub lx: u8,
    pub ly: u8,
    pub rx: u8,
    pub ry: u8,
    pub l2: u8,
    pub r2: u8,
    pub profile: Option<i32>,
    pub stop_l: Option<i32>,
    pub stop_r: Option<i32>,
    pub battery: Option<i32>,
    pub charging: bool,
    pub extras: u32,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct HidInputEvent {
    pub device: String,
    pub report_id: i32,
    pub data: String,
}
