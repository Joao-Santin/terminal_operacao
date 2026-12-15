//! Configurações locais deste terminal (cada computador tem as suas), editadas
//! na aba Configurações. Ficam em `%APPDATA%\terminal_operacao\config.json`
//! (ou ao lado do executável, se `APPDATA` não existir).
//!
//! A senha da aba Configurações NÃO fica aqui: quem confere é o servidor
//! (`SENHA_CONFIG_TERMINAL_OP` no `.env` de lá).

use std::{
    path::PathBuf,
    sync::{LazyLock, RwLock},
};

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};

pub const URL_PADRAO: &str = "http://localhost:3000";

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    /// Endereço do servidor, sem o `/api`. `None` = usar `BIPLAS_SERVER_URL` ou o padrão.
    pub servidor_url: Option<String>,
    /// Área em que este terminal trabalha. `None` = não definida.
    pub tipo: Option<TipoTerminal>,
    /// Porta serial da balança (ex.: "COM4"). `None` = usar `BALANCA_PORTA` ou nenhuma.
    pub balanca_porta: Option<String>,
    /// Velocidade da porta da balança. `None` = 9600.
    pub balanca_baud: Option<u32>,
    /// O que mandar para a balança pedir o peso.
    pub balanca_pedido: crate::balanca::Pedido,
    /// Injetora acompanhada (separador do Trello, ex.: "MAQUINA 3"). Na Injeção é
    /// a máquina do terminal (definida em Configurações); na Pesagem é a última
    /// escolhida na tela inicial.
    pub injetora: Option<String>,
    /// Família da fonte do programa. `None` = `FONTE_PADRAO` (embutida no executável).
    pub fonte: Option<String>,
    /// Tabela "Volumes lançados": linhas por coluna e colunas por janela. `None` = 10 × 3.
    pub volumes_linhas: Option<usize>,
    pub volumes_colunas: Option<usize>,
}

/// Fonte embutida no executável (não precisa estar instalada no computador).
pub const FONTE_PADRAO: &str = "JetBrainsMono Nerd Font";

/// Família da fonte em uso: a das configurações ou a padrão.
pub fn fonte() -> String {
    atual().fonte.filter(|f| !f.trim().is_empty()).unwrap_or_else(|| FONTE_PADRAO.into())
}

/// Área em que o terminal de operação trabalha.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TipoTerminal {
    Montagem,
    Pesagem,
    Injecao,
    Ferramentaria,
}

impl TipoTerminal {
    pub const TODOS: [TipoTerminal; 4] =
        [TipoTerminal::Montagem, TipoTerminal::Pesagem, TipoTerminal::Injecao, TipoTerminal::Ferramentaria];

    /// Terminais que acompanham a produção de uma injetora.
    pub fn usa_injetora(self) -> bool {
        matches!(self, TipoTerminal::Pesagem | TipoTerminal::Injecao)
    }
}

impl std::fmt::Display for TipoTerminal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            TipoTerminal::Montagem => "Montagem",
            TipoTerminal::Pesagem => "Pesagem",
            TipoTerminal::Injecao => "Injeção",
            TipoTerminal::Ferramentaria => "Ferramentaria",
        })
    }
}

static ATUAL: LazyLock<RwLock<Config>> = LazyLock::new(|| RwLock::new(ler().unwrap_or_default()));

/// Arquivo onde as configurações ficam guardadas.
pub fn caminho() -> PathBuf {
    let pasta = match std::env::var_os("APPDATA") {
        Some(p) => PathBuf::from(p).join("terminal_operacao"),
        None => std::env::current_exe()
            .ok()
            .and_then(|e| e.parent().map(PathBuf::from))
            .unwrap_or_else(|| PathBuf::from(".")),
    };
    pasta.join("config.json")
}

fn ler() -> Result<Config> {
    let p = caminho();
    if !p.exists() {
        return Ok(Config::default());
    }
    let texto = std::fs::read_to_string(&p).with_context(|| format!("não consegui ler {}", p.display()))?;
    serde_json::from_str(&texto).with_context(|| format!("{} está inválido", p.display()))
}

/// Configurações em uso.
pub fn atual() -> Config {
    ATUAL.read().map(|c| c.clone()).unwrap_or_default()
}

/// Grava no arquivo e passa a usar as novas configurações.
pub fn salvar(nova: Config) -> Result<()> {
    let p = caminho();
    if let Some(pasta) = p.parent() {
        std::fs::create_dir_all(pasta).with_context(|| format!("não consegui criar {}", pasta.display()))?;
    }
    std::fs::write(&p, serde_json::to_string_pretty(&nova)?).with_context(|| format!("não consegui gravar {}", p.display()))?;
    if let Ok(mut c) = ATUAL.write() {
        *c = nova;
    }
    Ok(())
}

/// Endereço do servidor em uso: o das configurações; senão `BIPLAS_SERVER_URL`; senão o padrão.
pub fn url_servidor() -> String {
    match atual().servidor_url.filter(|u| !u.trim().is_empty()) {
        Some(u) => u.trim().trim_end_matches('/').to_string(),
        None => url_padrao(),
    }
}

/// Endereço usado quando as configurações não definem um: `BIPLAS_SERVER_URL` ou o padrão.
pub fn url_padrao() -> String {
    std::env::var("BIPLAS_SERVER_URL")
        .unwrap_or_else(|_| URL_PADRAO.into())
        .trim()
        .trim_end_matches('/')
        .to_string()
}

/// Tipo (área) deste terminal, se definido.
pub fn tipo() -> Option<TipoTerminal> {
    atual().tipo
}

/// Porta da balança padrão (sem nada nas configurações): `BALANCA_PORTA` ou nenhuma.
pub fn porta_balanca_padrao() -> String {
    std::env::var("BALANCA_PORTA").unwrap_or_default().trim().to_string()
}

/// Como abrir a porta da balança, juntando configurações e `.env`.
pub fn ajuste_balanca() -> crate::balanca::Ajuste {
    let c = atual();
    crate::balanca::Ajuste {
        porta: c.balanca_porta.map(|p| p.trim().to_string()).filter(|p| !p.is_empty()).unwrap_or_else(porta_balanca_padrao),
        baud: c.balanca_baud.unwrap_or(crate::balanca::BAUD_PADRAO),
        pedido: c.balanca_pedido,
    }
}

/// Usuário do Windows (`USERNAME`).
pub fn usuario_windows() -> String {
    std::env::var("USERNAME").or_else(|_| std::env::var("USER")).unwrap_or_else(|_| "desconhecido".into())
}

/// Nome deste computador na rede.
pub fn maquina() -> String {
    std::env::var("COMPUTERNAME").or_else(|_| std::env::var("HOSTNAME")).unwrap_or_else(|_| "desconhecida".into())
}

/// Confere e arruma o endereço digitado. Vazio = `None` (volta ao padrão).
pub fn normalizar_url(texto: &str) -> Result<Option<String>> {
    let t = texto.trim();
    if t.is_empty() {
        return Ok(None);
    }
    let (esquema, resto) = match t.split_once("://") {
        Some((e, r)) if e.eq_ignore_ascii_case("http") || e.eq_ignore_ascii_case("https") => (e.to_ascii_lowercase(), r),
        Some(_) => bail!("o endereço deve começar com http:// ou https://"),
        None => ("http".to_string(), t),
    };
    let resto = resto.trim_end_matches('/');
    if resto.is_empty() || resto.contains(char::is_whitespace) {
        bail!("endereço inválido");
    }
    if resto.ends_with("/api") {
        bail!("informe o endereço sem o /api no final");
    }
    Ok(Some(format!("{esquema}://{resto}")))
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn normaliza_o_endereco() {
        assert_eq!(normalizar_url("  ").unwrap(), None);
        assert_eq!(normalizar_url("192.168.0.10:3000/").unwrap().as_deref(), Some("http://192.168.0.10:3000"));
        assert_eq!(normalizar_url("https://srv:8443").unwrap().as_deref(), Some("https://srv:8443"));
        assert!(normalizar_url("ftp://srv").is_err());
        assert!(normalizar_url("http://srv:3000/api").is_err());
        assert!(normalizar_url("http://").is_err());
    }
}
