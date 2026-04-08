fn main() {
    let mut res = winres::WindowsResource::new();
    res.set_icon("icon.ico");
    res.set("FileDescription", "FlatMark");
    res.set("ProductName", "FlatMark");
    res.compile().unwrap();
}
