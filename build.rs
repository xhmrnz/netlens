fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    let mut r = winresource::WindowsResource::new();
    r.set_icon_with_id("assets/icon.ico", "1");
    r.set("ProductName", "NetLens");
    r.set("FileDescription", "NetLens - pemantau jaringan");
    r.compile().expect("resource Windows");
}
