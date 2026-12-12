//! Compiles the window's own icons (icons/) into the app, with glib-compile-resources,
//! which comes with GTK's development files (libglib2.0-dev-bin, needed by libgtk-4-dev).

use std::path::PathBuf;
use std::process::Command;

fn main() {
    let out = PathBuf::from(std::env::var_os("OUT_DIR").expect("cargo sets OUT_DIR"));
    println!("cargo::rerun-if-changed=icons");
    let status = Command::new("glib-compile-resources")
        .args(["--sourcedir=icons", "--target"])
        .arg(out.join("dot-gui.gresource"))
        .arg("icons/icons.gresource.xml")
        .status()
        .expect("glib-compile-resources didn't run: install libglib2.0-dev-bin (it comes with libgtk-4-dev)");
    assert!(
        status.success(),
        "glib-compile-resources failed on icons/icons.gresource.xml"
    );
}
