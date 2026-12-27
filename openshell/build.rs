//! Makes the Rust side of OpenShell's interface from its own files in `proto/`.
//! `protox` reads them, so no `protoc` has to be installed.

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let files = ["proto/supervisor_middleware.proto", "proto/extension.proto"];
    for file in files {
        println!("cargo:rerun-if-changed={file}");
    }
    let read = protox::compile(files, ["proto"])?;
    // The client is for the tests: they play OpenShell.
    tonic_prost_build::configure().compile_fds(read)?;
    Ok(())
}
