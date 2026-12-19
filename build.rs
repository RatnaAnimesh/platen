fn main() {
    #[cfg(windows)]
    winresource::WindowsResource::new().set_icon("packaging/platen.ico").compile().expect("the program's icon");
}
