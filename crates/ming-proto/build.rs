#[path = "../../.upstream/source/easytier-proto/build/rpc.rs"]
mod rpc;

struct Unary;

impl prost_build::ServiceGenerator for Unary {
    fn generate(&mut self, mut service: prost_build::Service, output: &mut String) {
        if service.name == "MingControlService" {
            assert_eq!(
                service
                    .methods
                    .iter()
                    .map(|method| method.proto_name.as_str())
                    .collect::<Vec<_>>(),
                ["Hello", "GetPolicy", "Report", "Events"]
            );
            service.methods.pop();
        }
        rpc::ServiceGenerator::default().generate(service, output);
    }
}

fn main() -> std::io::Result<()> {
    let descriptor =
        std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap()).join("ming.bin");
    println!("cargo:rerun-if-changed=buf.yaml");
    let status = std::process::Command::new("buf")
        .args(["build", ".", "--as-file-descriptor-set", "-o"])
        .arg(&descriptor)
        .status()?;
    assert!(status.success(), "buf build failed");
    println!("cargo:rerun-if-changed=proto");
    println!("cargo:rerun-if-changed=../../.upstream/source/easytier-proto/build/rpc.rs");
    println!("cargo:rustc-check-cfg=cfg(feature, values(\"json-rpc\"))");
    prost_build::Config::new()
        .enable_type_names()
        .include_file("ming.rs")
        .service_generator(Box::new(Unary))
        .file_descriptor_set_path(descriptor)
        .skip_protoc_run()
        .compile_protos(&[] as &[&str], &[] as &[&str])
}
