//! Conexão com o servidor `biplas_server_claude`.
//!
//! Ao abrir, o terminal se conecta em `GET /api/notificacoes` (Server-Sent
//! Events), como o panorama_injetados. Isso basta para o servidor ver o
//! terminal em "programas ativos" (pelos headers `x-programa`, `x-usuario`,
//! `x-maquina`, `x-tipo-terminal`). Dos avisos que chegam, só interessam os
//! que mudam a produção mostrada (OPs, Trello, realizado parcial e, na
//! Injeção, os Dados P/ OP): viram [`Estado::Recarregar`].
//!
//! A conexão fica numa thread própria e é refeita sozinha se cair.

use std::{
    io::{BufRead, BufReader},
    sync::OnceLock,
    time::Duration,
};

use anyhow::{Context, Result};
use futures::channel::mpsc;
use reqwest::header::{HeaderMap, HeaderValue};

use crate::config::TipoTerminal;

/// Nome deste programa no header `x-programa`.
pub const PROGRAMA: &str = "terminal_operacao";
/// Espera antes de tentar reconectar.
const RECONEXAO: Duration = Duration::from_secs(3);

#[derive(Debug, Clone, PartialEq)]
pub enum Estado {
    Conectado,
    /// A conexão caiu ou não abriu; já vai tentar de novo.
    Desconectado(String),
    /// Os dados de produção podem ter mudado no servidor: recarregue.
    Recarregar,
    /// As permissões dos botões mudaram no servidor: recarregue.
    Permissoes,
}

/// Identifica este programa aberto (`x-cliente-id`).
pub fn cliente_id() -> &'static str {
    static ID: OnceLock<String> = OnceLock::new();
    ID.get_or_init(|| {
        let agora = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
        format!("terminal-{}-{}", std::process::id(), agora.as_nanos())
    })
}

/// Codifica para caber num header (só ASCII): "João" → "Jo%C3%A3o".
pub fn codificar(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// Cliente HTTP com `x-api-key` (se `BIPLAS_API_KEY` existir) e os headers de identificação.
fn cliente_http(tipo: Option<TipoTerminal>, tempo_limite: Option<Duration>) -> Result<reqwest::blocking::Client> {
    let mut headers = HeaderMap::new();
    if let Ok(chave) = std::env::var("BIPLAS_API_KEY")
        && !chave.trim().is_empty()
    {
        let mut valor = HeaderValue::from_str(chave.trim()).context("BIPLAS_API_KEY tem caracteres inválidos")?;
        valor.set_sensitive(true);
        headers.insert("x-api-key", valor);
    }
    let cod = |s: &str| HeaderValue::from_str(&codificar(s)).expect("codificado é ASCII");
    headers.insert("x-cliente-id", cod(cliente_id()));
    headers.insert("x-programa", HeaderValue::from_static(PROGRAMA));
    headers.insert("x-usuario", cod(&crate::config::usuario_windows()));
    headers.insert("x-maquina", cod(&crate::config::maquina()));
    if let Some(t) = tipo {
        headers.insert("x-tipo-terminal", cod(&t.to_string()));
    }
    Ok(reqwest::blocking::Client::builder().timeout(tempo_limite).default_headers(headers).build()?)
}

/// Lê `GET {raiz}{caminho}` como JSON (bloqueia: chame fora da interface).
pub fn get_json(raiz: &str, caminho: &str) -> Result<serde_json::Value> {
    let resp = cliente_http(crate::config::tipo(), Some(Duration::from_secs(60)))?
        .get(format!("{raiz}{caminho}"))
        .send()
        .map_err(|e| anyhow::anyhow!("sem conexão com o servidor em {raiz} ({e})"))?;
    let status = resp.status();
    if !status.is_success() {
        // O servidor responde {"erro": "..."}; mostra só a mensagem.
        let corpo = resp.text().unwrap_or_default();
        let msg = serde_json::from_str::<serde_json::Value>(&corpo)
            .ok()
            .and_then(|v| v["erro"].as_str().map(String::from))
            .unwrap_or(corpo);
        anyhow::bail!("{caminho} → {status}: {msg}");
    }
    let corpo = resp.text().with_context(|| format!("resposta incompleta do servidor em {caminho}"))?;
    serde_json::from_str(&corpo).with_context(|| format!("resposta inválida do servidor em {caminho}"))
}

/// `PUT {raiz}{caminho}` com JSON; devolve o JSON da resposta (bloqueia: chame fora da interface).
pub fn put_json(raiz: &str, caminho: &str, corpo: &serde_json::Value) -> Result<serde_json::Value> {
    enviar_json(reqwest::Method::PUT, raiz, caminho, corpo)
}

/// `POST {raiz}{caminho}` com JSON; devolve o JSON da resposta (bloqueia: chame fora da interface).
pub fn post_json(raiz: &str, caminho: &str, corpo: &serde_json::Value) -> Result<serde_json::Value> {
    enviar_json(reqwest::Method::POST, raiz, caminho, corpo)
}

fn enviar_json(metodo: reqwest::Method, raiz: &str, caminho: &str, corpo: &serde_json::Value) -> Result<serde_json::Value> {
    let resp = cliente_http(crate::config::tipo(), Some(Duration::from_secs(30)))?
        .request(metodo, format!("{raiz}{caminho}"))
        .header("content-type", "application/json")
        .body(corpo.to_string())
        .send()
        .map_err(|e| anyhow::anyhow!("sem conexão com o servidor em {raiz} ({e})"))?;
    let status = resp.status();
    let texto = resp.text().with_context(|| format!("resposta incompleta do servidor em {caminho}"))?;
    if !status.is_success() {
        let msg = serde_json::from_str::<serde_json::Value>(&texto)
            .ok()
            .and_then(|v| v["erro"].as_str().map(String::from))
            .unwrap_or(texto);
        anyhow::bail!("{msg} ({status})");
    }
    // Sem corpo (204 No Content): null.
    if texto.trim().is_empty() {
        return Ok(serde_json::Value::Null);
    }
    serde_json::from_str(&texto).with_context(|| format!("resposta inválida do servidor em {caminho}"))
}

/// Confere a senha da aba Configurações no servidor (`SENHA_CONFIG_TERMINAL_OP`
/// de lá; a senha em si nunca vem para o terminal). `Ok(false)` = senha errada.
/// Bloqueia: chame fora da interface.
pub fn verificar_senha(raiz: &str, senha: &str) -> Result<bool> {
    let caminho = "/api/terminal-op/config/verificar";
    let resp = cliente_http(crate::config::tipo(), Some(Duration::from_secs(15)))?
        .post(format!("{raiz}{caminho}"))
        .header("content-type", "application/json")
        .body(serde_json::json!({ "senha": senha }).to_string())
        .send()
        .map_err(|e| anyhow::anyhow!("sem conexão com o servidor em {raiz} ({e})"))?;
    let status = resp.status();
    if status == reqwest::StatusCode::UNAUTHORIZED {
        return Ok(false);
    }
    if !status.is_success() {
        let corpo = resp.text().unwrap_or_default();
        let msg = serde_json::from_str::<serde_json::Value>(&corpo)
            .ok()
            .and_then(|v| v["erro"].as_str().map(String::from))
            .unwrap_or(corpo);
        anyhow::bail!("{status}: {msg}");
    }
    Ok(true)
}

/// Lê `GET {raiz}{caminho}` como bytes (anexos; bloqueia: chame fora da interface).
pub fn get_bytes(raiz: &str, caminho: &str) -> Result<Vec<u8>> {
    let resp = cliente_http(crate::config::tipo(), Some(Duration::from_secs(120)))?
        .get(format!("{raiz}{caminho}"))
        .send()
        .map_err(|e| anyhow::anyhow!("sem conexão com o servidor em {raiz} ({e})"))?;
    let status = resp.status();
    if !status.is_success() {
        let corpo = resp.text().unwrap_or_default();
        let msg = serde_json::from_str::<serde_json::Value>(&corpo)
            .ok()
            .and_then(|v| v["erro"].as_str().map(String::from))
            .unwrap_or(corpo);
        anyhow::bail!("{caminho} → {status}: {msg}");
    }
    Ok(resp.bytes().with_context(|| format!("resposta incompleta do servidor em {caminho}"))?.to_vec())
}

/// O aviso é das permissões dos botões?
fn aviso_permissoes(dados: &str) -> bool {
    serde_json::from_str::<serde_json::Value>(dados)
        .is_ok_and(|v| v["tipo"] == "dados" && v["recurso"] == "permissoes_terminal")
}

/// O aviso (`data:` do SSE) pede para recarregar a produção?
fn aviso_recarrega(dados: &str, tipo: Option<TipoTerminal>) -> bool {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(dados) else { return false };
    match v["tipo"].as_str() {
        Some("conectado" | "atrasado") => true,
        Some("sync") => v["estado"] == "concluido",
        Some("dados") => match v["recurso"].as_str() {
            Some("parciais") => true,
            Some("dados_op" | "checklists" | "fiqi" | "checklist_setup" | "fiqi_assinada" | "instrucao_lida" | "volume_verificado" | "palet") => tipo == Some(TipoTerminal::Injecao),
            _ => false,
        },
        _ => false,
    }
}

/// Fluxo de estados para a `Subscription` da interface. `chave` = (endereço do
/// servidor, tipo do terminal): trocar qualquer um derruba esta conexão e abre outra.
pub fn fluxo(chave: &(String, Option<TipoTerminal>)) -> mpsc::UnboundedReceiver<Estado> {
    let (raiz, tipo) = chave.clone();
    let (tx, rx) = mpsc::unbounded();
    std::thread::spawn(move || {
        loop {
            if let Err(e) = escutar(&raiz, tipo, &tx)
                && tx.unbounded_send(Estado::Desconectado(format!("{e:#}"))).is_err()
            {
                return;
            }
            if tx.is_closed() {
                return;
            }
            std::thread::sleep(RECONEXAO);
        }
    });
    rx
}

/// Mantém a conexão aberta até ela cair (erro) ou a interface soltar o fluxo (Ok).
fn escutar(raiz: &str, tipo: Option<TipoTerminal>, tx: &mpsc::UnboundedSender<Estado>) -> Result<()> {
    let resp = cliente_http(tipo, None)?
        .get(format!("{raiz}/api/notificacoes"))
        .send()
        .map_err(|e| anyhow::anyhow!("sem conexão com o servidor em {raiz} ({e})"))?;
    let status = resp.status();
    if status == reqwest::StatusCode::UNAUTHORIZED {
        anyhow::bail!("o servidor em {raiz} recusou a chave: confira BIPLAS_API_KEY no .env (igual ao API_KEY do servidor)");
    }
    if !status.is_success() {
        anyhow::bail!("o servidor em {raiz} respondeu {status}");
    }
    if tx.unbounded_send(Estado::Conectado).is_err() {
        return Ok(());
    }
    for linha in BufReader::new(resp).lines() {
        let linha = linha?;
        if let Some(dados) = linha.strip_prefix("data:") {
            let dados = dados.trim();
            if aviso_recarrega(dados, tipo) && tx.unbounded_send(Estado::Recarregar).is_err() {
                return Ok(());
            }
            if aviso_permissoes(dados) && tx.unbounded_send(Estado::Permissoes).is_err() {
                return Ok(());
            }
        }
        if tx.is_closed() {
            return Ok(());
        }
    }
    anyhow::bail!("o servidor encerrou a conexão")
}
