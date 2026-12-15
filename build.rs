//! Gives the Windows program file its icon (the pipe). Nothing to do
//! on Linux, where the icon is set on the window.

fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    #[cfg(windows)]
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/icon.ico");
        res.compile().expect("the icon could not be added to the program");
    }
}
