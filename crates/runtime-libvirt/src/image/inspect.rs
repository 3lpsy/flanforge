use std::{path::Path, process::Stdio, time::Duration};

use flanforge_libvirt_wire::BaseImageManifest;
use serde_json::Value;
use tokio::{io::AsyncReadExt, process::Command};

use crate::RuntimeError;

const MAX_QEMU_INFO_BYTES: usize = 64 * 1_024;

/// One `qemu-img info` run, as a client span of the hypervisor's tooling.
pub(super) async fn qemu_img_info(
    image_path: &Path,
    qemu_img_path: &Path,
) -> Result<Value, RuntimeError> {
    flanforge_trace_context::operation_result(
        flanforge_trace_context::Operation::ImageInspect,
        run_qemu_img_info(image_path, qemu_img_path),
    )
    .await
}

async fn run_qemu_img_info(image_path: &Path, qemu_img_path: &Path) -> Result<Value, RuntimeError> {
    let mut child = Command::new(qemu_img_path)
        .args(["info", "--output=json", "--"])
        .arg(image_path)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .map_err(RuntimeError::manifest)?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| RuntimeError::manifest("qemu-img stdout is unavailable"))?;
    let capture = async {
        let mut bytes = Vec::new();
        let mut limited = stdout.take((MAX_QEMU_INFO_BYTES + 1) as u64);
        let read = limited.read_to_end(&mut bytes);
        let (_, status) = tokio::try_join!(read, child.wait())?;
        Ok::<_, std::io::Error>((status, bytes))
    };
    let result = tokio::time::timeout(Duration::from_secs(30), capture).await;
    let (status, stdout) = match result {
        Ok(Ok(result)) => result,
        Ok(Err(error)) => {
            let _ = child.kill().await;
            let _ = child.wait().await;
            return Err(RuntimeError::manifest(error));
        }
        Err(_) => {
            let _ = child.kill().await;
            let _ = child.wait().await;
            return Err(RuntimeError::Deadline);
        }
    };
    if !status.success() || stdout.len() > MAX_QEMU_INFO_BYTES {
        return Err(RuntimeError::manifest("qemu-img inspection failed"));
    }
    serde_json::from_slice(&stdout).map_err(RuntimeError::manifest)
}

pub(crate) async fn inspect_qcow2(
    image_path: &Path,
    qemu_img_path: &Path,
    manifest: &BaseImageManifest,
) -> Result<(), RuntimeError> {
    let document = qemu_img_info(image_path, qemu_img_path).await?;
    let is_standalone = document
        .get("backing-filename")
        .is_none_or(|value| value.is_null() || value.as_str() == Some(""));
    if document.get("format").and_then(Value::as_str) != Some("qcow2")
        || document.get("virtual-size").and_then(Value::as_u64) != Some(manifest.virtual_bytes())
        || !is_standalone
    {
        return Err(RuntimeError::manifest(
            "image format, virtual size, or backing-file state disagrees with the manifest",
        ));
    }
    Ok(())
}
