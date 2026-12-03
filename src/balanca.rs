//! Leitura da balança pela porta serial (ex.: COM4 via conversor USB CH340).
//!
//! A leitura fica numa thread própria: abre a porta, lê o que chegar e manda
//! os bytes crus para a interface, que separa em quadros e extrai o peso.
//! Se a porta não abrir ou cair, tenta de novo sozinha.
//!
//! Há balanças que transmitem sem parar e outras que só respondem a um pedido
//! (ex.: Toledo/Filizola respondem ao ENQ, 0x05). O pedido é escolhido na aba
//! Configurações.

use std::{
    io::{ErrorKind, Read, Write},
    time::{Duration, Instant},
};

use futures::channel::mpsc;
use serde::{Deserialize, Serialize};

pub const BAUD_PADRAO: u32 = 9600;
pub const BAUDS: [u32; 7] = [1200, 2400, 4800, 9600, 19200, 38400, 115200];
/// Espera antes de tentar abrir a porta de novo.
const REABRIR: Duration = Duration::from_secs(2);
/// Intervalo entre pedidos de peso (quando a balança precisa de pedido).
const INTERVALO_PEDIDO: Duration = Duration::from_millis(300);
/// Bytes sem separador a partir dos quais o que chegou vira um quadro mesmo assim.
const MAX_QUADRO: usize = 64;

/// O que mandar para a balança pedir o peso.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Pedido {
    /// A balança transmite sozinha.
    #[default]
    Nenhum,
    /// ENQ (0x05): Toledo, Filizola e outras.
    Enq,
    /// "P" + CR LF.
    LetraP,
}

impl Pedido {
    pub const TODOS: [Pedido; 3] = [Pedido::Nenhum, Pedido::Enq, Pedido::LetraP];

    fn bytes(self) -> Option<&'static [u8]> {
        match self {
            Pedido::Nenhum => None,
            Pedido::Enq => Some(&[0x05]),
            Pedido::LetraP => Some(b"P\r\n"),
        }
    }
}

impl std::fmt::Display for Pedido {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Pedido::Nenhum => "Nenhum (transmissão contínua)",
            Pedido::Enq => "ENQ 0x05 (Toledo, Filizola)",
            Pedido::LetraP => "\"P\" + CR LF",
        })
    }
}

/// Como abrir a porta. Mudar qualquer campo reabre a porta.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Ajuste {
    pub porta: String,
    pub baud: u32,
    pub pedido: Pedido,
}

#[derive(Debug, Clone)]
pub enum Evento {
    Aberta,
    /// A porta não abriu ou deu erro; já vai tentar de novo.
    Erro(String),
    Bytes(Vec<u8>),
}

/// Portas seriais existentes neste computador.
pub fn portas() -> Vec<String> {
    serialport::available_ports().map(|v| v.into_iter().map(|p| p.port_name).collect()).unwrap_or_default()
}

/// Fluxo de eventos da balança para a `Subscription` da interface.
pub fn fluxo(ajuste: &Ajuste) -> mpsc::UnboundedReceiver<Evento> {
    let ajuste = ajuste.clone();
    let (tx, rx) = mpsc::unbounded();
    std::thread::spawn(move || {
        loop {
            if let Err(e) = ler(&ajuste, &tx)
                && tx.unbounded_send(Evento::Erro(e)).is_err()
            {
                return;
            }
            if tx.is_closed() {
                return;
            }
            std::thread::sleep(REABRIR);
        }
    });
    rx
}

/// Lê até dar erro (Err) ou a interface soltar o fluxo (Ok).
fn ler(a: &Ajuste, tx: &mpsc::UnboundedSender<Evento>) -> Result<(), String> {
    if a.porta.trim().is_empty() {
        return Err("nenhuma porta definida".into());
    }
    let mut porta = serialport::new(a.porta.trim(), a.baud)
        .timeout(Duration::from_millis(100))
        .open()
        .map_err(|e| format!("não abriu {}: {e}", a.porta))?;
    // Alguns conversores/balanças só transmitem com DTR/RTS ligados.
    let _ = porta.write_data_terminal_ready(true);
    let _ = porta.write_request_to_send(true);
    if tx.unbounded_send(Evento::Aberta).is_err() {
        return Ok(());
    }

    let mut ultimo_pedido: Option<Instant> = None;
    let mut buf = [0u8; 256];
    loop {
        if tx.is_closed() {
            return Ok(());
        }
        if let Some(cmd) = a.pedido.bytes()
            && ultimo_pedido.is_none_or(|t| t.elapsed() >= INTERVALO_PEDIDO)
        {
            porta.write_all(cmd).map_err(|e| format!("erro ao enviar pedido em {}: {e}", a.porta))?;
            ultimo_pedido = Some(Instant::now());
        }
        match porta.read(&mut buf) {
            Ok(0) => {}
            Ok(n) => {
                if tx.unbounded_send(Evento::Bytes(buf[..n].to_vec())).is_err() {
                    return Ok(());
                }
            }
            Err(e) if e.kind() == ErrorKind::TimedOut => {}
            Err(e) => return Err(format!("erro de leitura em {}: {e}", a.porta)),
        }
    }
}

// ================================================= quadros e peso ===

/// Junta os bytes que chegam e separa em quadros (por CR, LF, STX ou ETX).
#[derive(Debug, Default)]
pub struct Montador {
    pendente: Vec<u8>,
}

impl Montador {
    /// Acrescenta bytes e devolve os quadros que fecharam.
    pub fn receber(&mut self, bytes: &[u8]) -> Vec<Vec<u8>> {
        let mut prontos = Vec::new();
        for &b in bytes {
            match b {
                b'\r' | b'\n' | 0x02 | 0x03 => {
                    if !self.pendente.is_empty() {
                        prontos.push(std::mem::take(&mut self.pendente));
                    }
                }
                _ => {
                    self.pendente.push(b);
                    if self.pendente.len() >= MAX_QUADRO {
                        prontos.push(std::mem::take(&mut self.pendente));
                    }
                }
            }
        }
        prontos
    }
}

/// Peso lido de um quadro.
#[derive(Debug, Clone, PartialEq)]
pub struct Peso {
    pub valor: f64,
    /// Unidade que veio no quadro (ex.: "kg"), se veio.
    pub unidade: Option<String>,
}

/// Procura o primeiro número (com sinal e decimais, ponto ou vírgula) no quadro.
pub fn extrair_peso(quadro: &[u8]) -> Option<Peso> {
    let s = String::from_utf8_lossy(quadro);
    let chars: Vec<char> = s.chars().collect();
    let inicio = chars.iter().position(|c| c.is_ascii_digit())?;
    let mut fim = inicio;
    while fim < chars.len() && (chars[fim].is_ascii_digit() || chars[fim] == '.' || chars[fim] == ',') {
        fim += 1;
    }
    let numero: String = chars[inicio..fim].iter().map(|&c| if c == ',' { '.' } else { c }).collect();
    let mut valor: f64 = numero.trim_end_matches('.').parse().ok()?;
    // Sinal: o caractere não-espaço logo antes do número.
    if chars[..inicio].iter().rev().find(|c| !c.is_whitespace()) == Some(&'-') {
        valor = -valor;
    }
    let resto: String = chars[fim..].iter().collect();
    let unidade = resto
        .split_whitespace()
        .next()
        .map(|u| u.trim_matches(|c: char| !c.is_ascii_alphabetic()).to_ascii_lowercase())
        .filter(|u| matches!(u.as_str(), "kg" | "g" | "lb" | "t"));
    Some(Peso { valor, unidade })
}

/// Texto legível do quadro: caracteres de controle viram <XX>.
pub fn texto_legivel(quadro: &[u8]) -> String {
    quadro
        .iter()
        .map(|&b| if (0x20..0x7F).contains(&b) { (b as char).to_string() } else { format!("<{b:02X}>") })
        .collect()
}

pub fn hex(quadro: &[u8]) -> String {
    quadro.iter().map(|b| format!("{b:02X}")).collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn separa_quadros() {
        let mut m = Montador::default();
        assert!(m.receber(b"  12.3").is_empty());
        assert_eq!(m.receber(b"45 kg\r\n\x02  1,500\x03"), vec![b"  12.345 kg".to_vec(), b"  1,500".to_vec()]);
    }

    #[test]
    fn extrai_o_peso() {
        assert_eq!(extrair_peso(b"ST,GS,+  12.345 kg"), Some(Peso { valor: 12.345, unidade: Some("kg".into()) }));
        assert_eq!(extrair_peso(b"  1,500"), Some(Peso { valor: 1.5, unidade: None }));
        assert_eq!(extrair_peso(b"- 0.250kg").map(|p| p.valor), Some(-0.25));
        assert_eq!(extrair_peso(b"IIIII"), None);
    }
}
