use crate::models::{DiskInfo, SystemMetrics};
use sysinfo::{Components, Disks, System};

pub struct Monitor {
    system: System,
    disks: Disks,
    components: Components,
}

impl Monitor {
    pub fn new() -> Self {
        let mut system = System::new_all();
        system.refresh_cpu_all();
        Self {
            system,
            disks: Disks::new_with_refreshed_list(),
            components: Components::new_with_refreshed_list(),
        }
    }

    pub fn refresh(&mut self) -> SystemMetrics {
        self.system.refresh_cpu_all();
        self.system.refresh_memory();
        self.disks.refresh(true);
        self.components.refresh(true);
        SystemMetrics {
            cpu: self.system.global_cpu_usage(),
            cores: self
                .system
                .cpus()
                .iter()
                .map(|cpu| cpu.cpu_usage())
                .collect(),
            memory_used: self.system.used_memory(),
            memory_total: self.system.total_memory(),
            swap_used: self.system.used_swap(),
            swap_total: self.system.total_swap(),
            disks: self
                .disks
                .list()
                .iter()
                .map(|disk| DiskInfo {
                    name: disk.name().to_string_lossy().into_owned(),
                    mount: disk.mount_point().to_path_buf(),
                    total: disk.total_space(),
                    available: disk.available_space(),
                })
                .collect(),
            os: System::long_os_version()
                .or_else(System::name)
                .unwrap_or_else(|| "Unknown OS".into()),
            host: System::host_name().unwrap_or_else(|| "Unknown host".into()),
            temperatures: self
                .components
                .list()
                .iter()
                .filter_map(|component| {
                    component
                        .temperature()
                        .map(|temperature| (component.label().to_owned(), temperature))
                })
                .collect(),
        }
    }
}
