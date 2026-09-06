fn main() {
    #[cfg(windows)]
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("anneal.ico");
        res.set("ProductName", "Anneal");
        res.set("FileDescription", "Anneal - Application Testing Framework");
        res.set("CompanyName", "Anneal");
        res.set("LegalCopyright", "Anneal");
        if let Err(e) = res.compile() {
            eprintln!("warning: failed to embed Windows resources: {}", e);
        }
    }
}
