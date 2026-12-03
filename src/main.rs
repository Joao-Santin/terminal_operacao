//! Terminal de operação: interface (iced, tema Gruvbox) que fica numa área
//! (Montagem, Pesagem, Injeção ou Ferramentaria) e se conecta ao servidor `biplas_server_claude`.
//!
//! Variáveis de ambiente (lidas também do `.env`, veja `.env.example`):
//!   SENHA_CONFIG       senha para entrar na aba Configurações (obrigatória para acessá-la)
//!   BIPLAS_SERVER_URL  endereço do servidor (padrão: http://localhost:3000); o definido na
//!                      aba Configurações (em %APPDATA%\terminal_operacao) tem prioridade
//!   BIPLAS_API_KEY     chave enviada em x-api-key, se o servidor exigir
//!   BALANCA_PORTA      porta serial da balança (ex.: COM4); a da aba Configurações tem prioridade
//!
//! O `.env` é procurado na pasta atual e nas acima dela; se não achar, na pasta
//! do executável e nas acima. Variáveis já definidas no sistema têm prioridade.

mod balanca;
mod conexao;
mod config;
mod gui;
mod operador;
mod producao;
mod rfid;

/// Carrega o `.env` da pasta atual (ou acima); se não houver, o da pasta do executável
/// (ou acima), para funcionar também ao abrir o `.exe` direto de `target\release`.
fn carregar_env() {
    if dotenvy::dotenv().is_ok() {
        return;
    }
    let Ok(exe) = std::env::current_exe() else { return };
    for pasta in exe.ancestors().skip(1) {
        if dotenvy::from_path(pasta.join(".env")).is_ok() {
            return;
        }
    }
}

fn main() {
    carregar_env();
    if let Err(e) = gui::executar() {
        eprintln!("Erro na interface: {e}");
        std::process::exit(1);
    }
}
