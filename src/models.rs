use std::path::PathBuf;
use std::time::SystemTime;

#[derive(Debug, Clone, Default)]
pub struct SystemMetrics {
    pub cpu: f32,
    pub cores: Vec<f32>,
    pub memory_used: u64,
    pub memory_total: u64,
    pub swap_used: u64,
    pub swap_total: u64,
    pub disks: Vec<DiskInfo>,
    pub os: String,
    pub host: String,
    pub temperatures: Vec<(String, f32)>,
}

#[derive(Debug, Clone)]
pub struct DiskInfo {
    pub name: String,
    pub mount: PathBuf,
    pub total: u64,
    pub available: u64,
}

#[derive(Debug, Clone)]
pub struct JunkItem {
    pub category: String,
    pub path: PathBuf,
    pub modified: Option<SystemTime>,
    pub size: u64,
    pub is_directory: bool,
    pub selected: bool,
}

#[derive(Debug, Clone)]
pub struct DuplicateGroup {
    pub files: Vec<JunkItem>,
}

#[derive(Debug, Clone, Default)]
pub struct CleanResult {
    pub removed: Vec<PathBuf>,
    pub errors: Vec<String>,
}
