//! Gives the program its icon on Windows. The others have it beside the program.

fn main() {
    println!("cargo:rerun-if-changed=packaging/nigredo.ico");
    #[cfg(windows)]
    {
        let mut about = winresource::WindowsResource::new();
        about.set_icon("packaging/nigredo.ico");
        about.set("ProductName", "Nigredo");
        about.set("FileDescription", "Nigredo");
        about.compile().expect("the icon of the program");
    }
}
