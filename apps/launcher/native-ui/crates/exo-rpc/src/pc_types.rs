use serde::Deserialize;

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PcAbout {
    pub gpu: Option<String>,
    pub vendor: Option<String>,
    pub driver: Option<String>,
    pub driver_date: Option<String>,
    pub cpu: Option<String>,
    pub board: Option<String>,
    pub windows: Option<String>,
    pub windows_build: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PcAboutReply {
    pub ok: bool,
    pub about: PcAbout,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PcDriverLatest {
    pub version: String,
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub size: i64,
    pub released: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PcDriverComponent {
    pub key: String,
    pub name: String,
    pub keep: bool,
    pub lose: String,
    #[serde(default)]
    pub change: bool,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PcGpu {
    #[serde(default)]
    pub vendor: String,
    pub card: Option<String>,
    pub installed: Option<String>,
    pub latest: Option<PcDriverLatest>,
    pub busy: Option<String>,
    pub updating: Option<String>,
    pub can_roll_back: bool,
    pub components: Option<Vec<PcDriverComponent>>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PcChipset {
    #[serde(default)]
    pub vendor: String,
    pub installed: Option<String>,
    pub latest: Option<String>,
    pub phase: Option<String>,
    pub reason: Option<String>,
    pub busy: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PcDriversReply {
    pub ok: bool,
    pub message: Option<String>,
    pub gpu: Option<PcGpu>,
    pub chipset: Option<PcChipset>,
    #[serde(default)]
    pub checked_now: bool,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PcChipsetReply {
    pub ok: bool,
    pub message: Option<String>,
    pub chipset: Option<PcChipset>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PcDriverActionReply {
    pub ok: bool,
    pub message: Option<String>,
    pub version: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PcDriverStep {
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub phase: String,
    pub version: Option<String>,
    pub message: Option<String>,
}
