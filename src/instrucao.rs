//! Instrução de operação lida e assinada pelo operador (só Injeção): quando
//! entra um operador que ainda não trabalhou numa OP da injetora, o terminal
//! mostra a instrução de operação e as fotos das FIQIs dela e o operador
//! assina passando a própria tag de novo. Fica no servidor
//! (`/api/terminal-op/instrucao-lida`), uma por OP e operador.

use std::collections::HashSet;

use serde::Deserialize;
use serde_json::{Value, json};

use crate::setup::em_thread;

const CAMINHO: &str = "/api/terminal-op/instrucao-lida";

/// Quem já assinou a instrução de qual OP.
#[derive(Debug, Clone, Deserialize)]
pub struct Lida {
    pub op: i64,
    pub operador_cpf: String,
}

/// (OP, CPF só com dígitos).
pub type Chave = (i64, String);

pub fn so_digitos(s: &str) -> String {
    s.chars().filter(char::is_ascii_digit).collect()
}

fn chaves(lista: Vec<Lida>) -> HashSet<Chave> {
    lista.into_iter().map(|l| (l.op, so_digitos(&l.operador_cpf))).collect()
}

/// Quem já assinou nas OPs.
pub async fn listar_async(raiz: String, ops: Vec<i64>) -> Result<HashSet<Chave>, String> {
    em_thread(move || {
        if ops.is_empty() {
            return Ok(HashSet::new());
        }
        let lista = ops.iter().map(i64::to_string).collect::<Vec<_>>().join(",");
        let v = crate::conexao::get_json(&raiz, &format!("{CAMINHO}?ops={lista}"))?;
        Ok(chaves(serde_json::from_value(v)?))
    })
    .await
}

/// Grava a assinatura; devolve as OPs que o operador já assinou (entre as enviadas).
pub async fn assinar_async(raiz: String, corpo: Value) -> Result<HashSet<Chave>, String> {
    em_thread(move || Ok(chaves(serde_json::from_value(crate::conexao::post_json(&raiz, CAMINHO, &corpo)?)?))).await
}

/// Popup aberto para o operador ler e assinar.
#[derive(Debug, Clone)]
pub struct Leitura {
    pub nome: String,
    pub cpf: String,
    /// OPs a assinar, com as FIQIs mostradas (id, versão).
    pub ops: Vec<(i64, Vec<(i64, i64)>)>,
    /// Esperando a tag do operador.
    pub assinando: bool,
    /// Enviando ao servidor.
    pub enviando: bool,
    pub aviso: Option<String>,
}

impl Leitura {
    pub fn corpo(&self, tag: &str, injetora: Option<&str>) -> Value {
        let ops: Vec<Value> = self
            .ops
            .iter()
            .map(|(op, fiqis)| {
                let fiqis: Vec<Value> = fiqis.iter().map(|(id, versao)| json!({ "id": id, "versao": versao })).collect();
                json!({ "op": op, "fiqis": fiqis })
            })
            .collect();
        json!({
            "operador": { "nome": self.nome, "cpf": self.cpf },
            "assinatura": { "tag": tag, "em": chrono::Utc::now().to_rfc3339() },
            "injetora": injetora,
            "ops": ops,
        })
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn le_o_que_o_servidor_devolve_e_monta_o_corpo() {
        let v = json!([{ "id": 1, "op": 1382, "operador_nome": "Maria", "operador_cpf": "439.533.548-92" }]);
        let lidas = chaves(serde_json::from_value(v).unwrap());
        assert!(lidas.contains(&(1382, "43953354892".to_string())));

        let l = Leitura {
            nome: "Maria".into(),
            cpf: "43953354892".into(),
            ops: vec![(1382, vec![(5, 3)])],
            assinando: true,
            enviando: false,
            aviso: None,
        };
        let c = l.corpo("abc", Some("MAQUINA 8"));
        assert_eq!(c["ops"][0]["fiqis"][0], json!({ "id": 5, "versao": 3 }));
        assert_eq!(c["assinatura"]["tag"], "abc");
        assert_eq!(c["operador"]["cpf"], "43953354892");
    }
}
