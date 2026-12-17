fn main() {
    #[cfg(windows)]
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/Volumen.ico");
        // É o nome que o Windows mostra no Gerenciador de Tarefas e no mixer.
        res.set("ProductName", "Volumen");
        res.set("FileDescription", "Volumen");
        res.compile()
            .expect("falha ao embutir o ícone no exe (assets/Volumen.ico)");
    }
}
