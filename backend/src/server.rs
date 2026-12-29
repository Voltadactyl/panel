use std::path::Path;

use axum::{Json, extract::State};
use serde::Serialize;
use sysinfo::{Disks, System};

use crate::AppState;

#[derive(Serialize)]
pub struct Usage {
    used: u64,
    total: u64,
}

#[derive(Serialize)]
pub struct Server {
    hostname: Option<String>,
    os: Option<String>,
    kernel: Option<String>,
    uptime_seconds: Option<u64>,
    cpu_count: usize,
    cpu_percent: f32,
    memory: Usage,
    /// The disk mounted at `/`, when there is one.
    disk: Option<Usage>,
}

pub async fn show(State(state): State<AppState>) -> Json<Server> {
    let (cpu_count, cpu_percent, memory) = {
        let mut system = state.system.lock().unwrap_or_else(|e| e.into_inner());
        system.refresh_cpu_usage();
        system.refresh_memory();
        (
            system.cpus().len(),
            system.global_cpu_usage(),
            Usage {
                used: system.used_memory(),
                total: system.total_memory(),
            },
        )
    };
    let disk = Disks::new_with_refreshed_list().ok().and_then(|disks| {
        let root = disks
            .iter()
            .find(|disk| disk.mount_point() == Path::new("/"))?;
        Some(Usage {
            used: root.total_space().saturating_sub(root.available_space()),
            total: root.total_space(),
        })
    });

    Json(Server {
        hostname: System::host_name().ok(),
        os: System::long_os_version().ok(),
        kernel: System::kernel_version().ok(),
        uptime_seconds: System::uptime().ok(),
        cpu_count,
        cpu_percent,
        memory,
        disk,
    })
}
