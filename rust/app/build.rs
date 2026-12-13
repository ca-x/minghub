use std::{env, path::PathBuf, process::Command};

fn main() -> anyhow::Result<()> {
    let proto = "../../.upstream/source/easytier-proto/proto";
    println!("cargo:rerun-if-changed={proto}");
    println!("cargo:rerun-if-changed=../../buf.yaml");
    println!("cargo:rerun-if-changed=../../upstream.rev");
    println!("cargo:rerun-if-changed=../../web/dist");
    anyhow::ensure!(
        std::path::Path::new("../../web/dist/index.html").is_file(),
        "build the UI first: npm ci --prefix web && npm run build --prefix web"
    );
    anyhow::ensure!(
        std::fs::read_to_string("../../.upstream/revision")?.trim()
            == include_str!("../../upstream.rev").trim(),
        "run scripts/prepare.py to refresh upstream"
    );
    let descriptor =
        PathBuf::from(env::var_os("OUT_DIR").expect("Cargo OUT_DIR")).join("easytier.bin");
    let status = Command::new("buf")
        .args(["build", ".", "--as-file-descriptor-set", "-o"])
        .arg(&descriptor)
        .current_dir("../..")
        .status()?;
    anyhow::ensure!(status.success(), "buf build failed");
    let mut config = prost_build::Config::new();
    config
        .file_descriptor_set_path(descriptor)
        .skip_protoc_run();
    for package in ["common", "peer_rpc", "acl", "core_config", "api.instance"] {
        config.extern_path(
            format!(".{package}"),
            format!("::easytier::proto::{}", package.replace('.', "::")),
        );
    }
    config.compile_protos(&[] as &[&str], &[] as &[&str])?;
    Ok(())
}
