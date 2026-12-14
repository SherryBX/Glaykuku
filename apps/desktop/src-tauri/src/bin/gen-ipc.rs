use glaykuku_desktop_lib::{default_bindings_path, export_ipc_bindings};

fn main() {
    let path = default_bindings_path();
    if let Err(err) = export_ipc_bindings(&path) {
        eprintln!("gen-ipc failed: {err:#}");
        std::process::exit(1);
    }
    println!("Exported IPC bindings to {}", path.display());
}
