fn main() {
    #[cfg(target_os = "windows")]
    {
        let mut res = winres::WindowsResource::new();
        let ico = std::path::Path::new("../../assets/icon/app_icon.ico");
        if ico.exists() {
            res.set_icon(ico.to_str().unwrap());
        }
        res.set("ProductName", "LumaStage");
        res.set("FileDescription", "Real-time 3D Desktop Avatar Engine");
        res.compile().expect("Windows resources");
    }
}
