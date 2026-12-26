fn main() {
    #[cfg(windows)]
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("anneal.ico");
        res.set("ProductName", "Anneal");
        res.set("FileDescription", "Anneal - Application Testing Framework");
        res.set("CompanyName", "yumewaka");
        res.set(
            "LegalCopyright",
            "Copyright (c) 2026 yumewaka. Licensed under MIT OR Apache-2.0.",
        );
        if let Err(e) = res.compile() {
            eprintln!("warning: failed to embed Windows resources: {}", e);
        }
    }
}
