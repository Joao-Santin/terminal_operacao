//! Quem é o operador de uma tag RFID: `GET /api/rh/funcionarios?tag=` do
//! servidor, que cruza `employee_tags` (`{"cpf": "tag"}`) das informações
//! adicionais do RH (`rh_info_adicional`) com os cadastros do AFD atual.

use std::path::PathBuf;

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Funcionário dono da tag.
#[derive(Debug, Clone, PartialEq)]
pub struct Operador {
    pub nome: String,
    pub cpf: String,
    /// Desligado (último dia já passou).
    pub ativo: bool,
}

/// Busca em outra thread. `Ok(None)` = nenhum funcionário com essa tag.
pub async fn buscar_async(raiz: String, tag: String) -> Result<Option<Operador>, String> {
    let (tx, rx) = futures::channel::oneshot::channel();
    std::thread::spawn(move || {
        let _ = tx.send(buscar(&raiz, &tag).map_err(|e| format!("{e:#}")));
    });
    rx.await.unwrap_or_else(|_| Err("a busca foi interrompida".into()))
}

pub fn buscar(raiz: &str, tag: &str) -> Result<Option<Operador>> {
    let caminho = format!("/api/rh/funcionarios?tag={}", crate::conexao::codificar(tag.trim()));
    let lista = crate::conexao::get_json(raiz, &caminho)?;
    Ok(primeiro(&lista))
}

/// O servidor não deixa a mesma tag em dois funcionários; se vier mais de um, fica o ativo.
fn primeiro(lista: &Value) -> Option<Operador> {
    let todos: Vec<Operador> = lista
        .as_array()?
        .iter()
        .filter(|f| !f["teste"].as_bool().unwrap_or(false))
        .map(|f| Operador {
            nome: f["nome"].as_str().unwrap_or_default().trim().to_string(),
            cpf: f["cpf"].as_str().unwrap_or_default().trim().to_string(),
            ativo: f["ativo"].as_bool().unwrap_or(true),
        })
        .collect();
    todos.iter().find(|o| o.ativo).or(todos.first()).cloned()
}

// ============================================== histórico de operadores ===

/// Turnos guardados no histórico (os mais antigos saem).
const MAX_TURNOS: usize = 50;

/// Período em que um operador ficou ativo neste terminal (horários em segundos Unix).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Turno {
    pub nome: String,
    pub cpf: String,
    pub inicio: i64,
    /// `None` = é o operador ativo agora.
    pub fim: Option<i64>,
}

impl Turno {
    /// Quanto tempo ficou (ou está) ativo, até `agora` se ainda não acabou.
    pub fn duracao(&self, agora: i64) -> i64 {
        (self.fim.unwrap_or(agora) - self.inicio).max(0)
    }
}

/// Operador ativo: o do último turno ainda aberto.
pub fn ativo(turnos: &[Turno]) -> Option<&Turno> {
    turnos.last().filter(|t| t.fim.is_none())
}

/// Passou a tag de `o` em `em`. Se é outro operador, fecha o turno do anterior e
/// abre um novo; a mesma pessoa passando de novo não muda nada. `true` = mudou.
pub fn registrar(turnos: &mut Vec<Turno>, o: &Operador, em: i64) -> bool {
    if ativo(turnos).is_some_and(|t| t.cpf == o.cpf) {
        return false;
    }
    if let Some(t) = turnos.last_mut().filter(|t| t.fim.is_none()) {
        t.fim = Some(em.max(t.inicio));
    }
    turnos.push(Turno { nome: o.nome.clone(), cpf: o.cpf.clone(), inicio: em, fim: None });
    if turnos.len() > MAX_TURNOS {
        turnos.drain(..turnos.len() - MAX_TURNOS);
    }
    true
}

/// 5100 s → "1H25M".
pub fn duracao(segundos: i64) -> String {
    let min = segundos.max(0) / 60;
    format!("{}H{}M", min / 60, min % 60)
}

/// Arquivo do histórico, ao lado das configurações.
fn caminho_turnos() -> PathBuf {
    crate::config::caminho().with_file_name("operadores.json")
}

/// Histórico salvo (vazio se não existe ou não deu para ler).
pub fn carregar_turnos() -> Vec<Turno> {
    std::fs::read_to_string(caminho_turnos()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

pub fn salvar_turnos(turnos: &[Turno]) -> Result<()> {
    let p = caminho_turnos();
    if let Some(pasta) = p.parent() {
        std::fs::create_dir_all(pasta).with_context(|| format!("não consegui criar {}", pasta.display()))?;
    }
    std::fs::write(&p, serde_json::to_string_pretty(turnos)?).with_context(|| format!("não consegui gravar {}", p.display()))
}

/// "43953354892" → "439.533.548-92" (outro tamanho fica como está).
pub fn cpf(s: &str) -> String {
    if s.len() != 11 || !s.bytes().all(|b| b.is_ascii_digit()) {
        return s.to_string();
    }
    format!("{}.{}.{}-{}", &s[..3], &s[3..6], &s[6..9], &s[9..])
}

#[cfg(test)]
mod testes {
    use serde_json::json;

    use super::*;

    #[test]
    fn pega_o_ativo_e_ignora_teste() {
        let l = json!([
            {"cpf": "1", "nome": "Teste", "teste": true, "ativo": true},
            {"cpf": "2", "nome": "Antigo", "ativo": false},
            {"cpf": "3", "nome": "Maria", "ativo": true},
        ]);
        assert_eq!(primeiro(&l).unwrap().nome, "Maria");
        assert_eq!(primeiro(&json!([])), None);
        assert_eq!(cpf("43953354892"), "439.533.548-92");
        assert_eq!(cpf("123"), "123");
    }

    #[test]
    fn troca_de_operador_fecha_o_turno_anterior() {
        let maria = Operador { nome: "Maria".into(), cpf: "1".into(), ativo: true };
        let joao = Operador { nome: "João".into(), cpf: "2".into(), ativo: true };
        let mut t = Vec::new();
        assert!(registrar(&mut t, &maria, 1000));
        // A mesma pessoa passando de novo não abre outro turno.
        assert!(!registrar(&mut t, &maria, 2000));
        assert!(registrar(&mut t, &joao, 1000 + 5100));
        assert_eq!(t.len(), 2);
        assert_eq!(t[0].fim, Some(6100));
        assert_eq!(duracao(t[0].duracao(0)), "1H25M");
        assert_eq!(ativo(&t).unwrap().nome, "João");
        assert_eq!(duracao(t[1].duracao(6100 + 59)), "0H0M");
        assert_eq!(duracao(36_000 + 120), "10H2M");
    }
}
