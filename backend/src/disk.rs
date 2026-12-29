//! Docker can't limit the disk space of a container on most servers, so the panel measures it
//! and stops the services that use too much.

use std::{collections::HashMap, io, path::Path, time::Duration};

use serde::Deserialize;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::UnixStream,
    time::timeout,
};

/// What a container uses on its node.
pub struct Usage {
    pub bytes: u64,
    pub is_running: bool,
}

/// Docker's answer, which has two forms. The nested one is from version 29 and later.
#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Report {
    containers: Option<Vec<Container>>,
    volumes: Option<Vec<Volume>>,
    container_usage: Option<Items<Container>>,
    volume_usage: Option<Items<Volume>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Items<T> {
    items: Option<Vec<T>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Container {
    names: Option<Vec<String>>,
    state: Option<String>,
    size_rw: Option<i64>,
    mounts: Option<Vec<Mount>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Mount {
    name: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Volume {
    name: String,
    usage_data: Option<UsageData>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct UsageData {
    /// -1 if Docker doesn't know.
    size: i64,
}

/// Measures every container on the server that has its Docker socket here, by name.
///
/// Doesn't use the Docker library, because that only reads the newest form of the answer.
pub async fn measure(socket: &Path) -> io::Result<HashMap<String, Usage>> {
    let ask = async {
        let mut stream = UnixStream::connect(socket).await?;
        // The old version of HTTP keeps the answer in one piece.
        let request = "GET /system/df?type=container&type=volume&verbose=1 HTTP/1.0\r\n\
                       Host: docker\r\n\r\n";
        stream.write_all(request.as_bytes()).await?;
        let mut answer = Vec::new();
        stream.read_to_end(&mut answer).await?;
        Ok::<_, io::Error>(answer)
    };
    // Docker goes over every file, which can take a while.
    let answer = timeout(Duration::from_secs(10 * 60), ask).await??;
    let split = answer
        .windows(4)
        .position(|bytes| bytes == b"\r\n\r\n")
        .ok_or(io::Error::other("Docker gave no answer"))?;
    let (head, body) = (&answer[..split], &answer[split + 4..]);
    if !head
        .split(|byte| *byte == b' ')
        .nth(1)
        .is_some_and(|status| status == b"200")
    {
        return Err(io::Error::other(String::from_utf8_lossy(body)));
    }
    Ok(read(serde_json::from_slice(body)?))
}

fn read(report: Report) -> HashMap<String, Usage> {
    let size = |bytes: i64| u64::try_from(bytes).unwrap_or(0);
    let volumes: HashMap<String, u64> = report
        .volumes
        .or(report.volume_usage.and_then(|usage| usage.items))
        .unwrap_or_default()
        .into_iter()
        .filter_map(|volume| Some((volume.name, size(volume.usage_data?.size))))
        .collect();
    report
        .containers
        .or(report.container_usage.and_then(|usage| usage.items))
        .unwrap_or_default()
        .into_iter()
        .filter_map(|container| {
            let name = container.names?.first()?.trim_start_matches('/').to_owned();
            let mounts = container.mounts.unwrap_or_default();
            let used: u64 = mounts
                .iter()
                .filter_map(|mount| volumes.get(mount.name.as_ref()?))
                .sum();
            let usage = Usage {
                bytes: used + size(container.size_rw.unwrap_or(0)),
                is_running: container.state.as_deref() == Some("running"),
            };
            Some((name, usage))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::read;

    #[test]
    fn both_forms_are_read() {
        let containers = r#"[{"Names":["/a"],"State":"running","SizeRw":5,
            "Mounts":[{"Type":"volume","Name":"v"},{"Type":"bind"}]},
            {"Names":["/b"],"State":"exited"}]"#;
        let volumes = r#"[{"Name":"v","UsageData":{"RefCount":1,"Size":100}},
            {"Name":"w","UsageData":{"RefCount":0,"Size":-1}}]"#;
        for report in [
            format!(r#"{{"Containers":{containers},"Volumes":{volumes}}}"#),
            format!(
                r#"{{"ContainerUsage":{{"Items":{containers}}},"VolumeUsage":{{"Items":{volumes}}}}}"#
            ),
        ] {
            let usage = read(serde_json::from_str(&report).unwrap());
            assert_eq!(usage["a"].bytes, 105);
            assert!(usage["a"].is_running && !usage["b"].is_running);
            assert_eq!(usage["b"].bytes, 0);
        }
        assert!(read(serde_json::from_str("{}").unwrap()).is_empty());
    }
}
