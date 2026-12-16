//! Palets fechados (só Injeção): uma faixa de volumes de um item da OP que
//! saiu da máquina. Fica no servidor (`/api/terminal-op/palets`). Quem retira
//! (ou altera, ou apaga) se identifica com a tag RFID. Um volume não pode
//! estar em dois palets (o terminal avisa e o servidor confere).

use serde::Deserialize;
use serde_json::{Value, json};

use crate::setup::em_thread;

const CAMINHO: &str = "/api/terminal-op/palets";

/// Palet fechado, como o servidor devolve.
#[derive(Debug, Clone, Deserialize)]
pub struct Palet {
    pub id: i64,
    pub op: i64,
    /// Posição do item na OP.
    pub linha: usize,
    pub cod_produto: i64,
    pub volume_inicio: usize,
    pub volume_fim: usize,
    /// Peças, como estavam ao fechar (ou alterar).
    pub quant: f64,
    pub retirador_nome: String,
    /// RFC 3339.
    pub retirado_em: String,
    pub alterado_nome: Option<String>,
    pub alterado_em: Option<String>,
}

impl Palet {
    pub fn volumes(&self) -> usize {
        self.volume_fim + 1 - self.volume_inicio
    }

    pub fn contem(&self, n: usize) -> bool {
        (self.volume_inicio..=self.volume_fim).contains(&n)
    }

    /// É do item (OP, posição, produto)?
    pub fn do_item(&self, op: i64, linha: usize, cod_produto: i64) -> bool {
        self.op == op && self.linha == linha && self.cod_produto == cod_produto
    }
}

/// Palet de `palets` (do mesmo item) que já tem algum volume da faixa (`fora`: o que está sendo alterado).
pub fn conflito<'a>(palets: &[&'a Palet], inicio: usize, fim: usize, fora: Option<i64>) -> Option<&'a Palet> {
    palets
        .iter()
        .copied()
        .filter(|p| Some(p.id) != fora)
        .find(|p| p.volume_inicio <= fim && p.volume_fim >= inicio)
}

/// Início padrão para fechar um palet até o volume `n`: o volume depois do
/// último fechado antes dele (sem nenhum, o primeiro).
pub fn inicio_padrao(palets: &[&Palet], n: usize) -> usize {
    palets.iter().filter(|p| p.volume_fim < n).map(|p| p.volume_fim + 1).max().unwrap_or(1)
}

/// O que a janela do palet está fazendo.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Modo {
    Fechar,
    Alterar(i64),
    Apagar(i64),
}

/// Janela de fechar (ou alterar, ou apagar) um palet.
#[derive(Debug, Clone)]
pub struct FormPalet {
    pub op: i64,
    pub linha: usize,
    pub cod_produto: i64,
    /// "código · descrição".
    pub produto: String,
    pub modo: Modo,
    pub inicio: usize,
    pub fim: usize,
    /// Esperando a tag de quem retira (altera, apaga).
    pub esperando_tag: bool,
    pub enviando: bool,
    pub aviso: Option<String>,
}

impl FormPalet {
    /// Caminho, método (PUT?) e corpo para o servidor. `quant`: peças da faixa.
    pub fn pedido(&self, tag: &str, quant: f64, injetora: Option<&str>, operador: Option<(&str, &str)>) -> (String, bool, Value) {
        let retirador = json!({ "tag": tag, "em": chrono::Utc::now().to_rfc3339() });
        match self.modo {
            Modo::Fechar => (
                CAMINHO.into(),
                false,
                json!({
                    "op": self.op, "linha": self.linha, "cod_produto": self.cod_produto,
                    "volume_inicio": self.inicio, "volume_fim": self.fim, "quant": quant,
                    "produto": self.produto, "injetora": injetora,
                    "operador": operador.map(|(nome, cpf)| json!({ "nome": nome, "cpf": cpf })),
                    "retirador": retirador,
                }),
            ),
            Modo::Alterar(id) => (
                format!("{CAMINHO}/{id}"),
                true,
                json!({ "volume_inicio": self.inicio, "volume_fim": self.fim, "quant": quant, "retirador": retirador }),
            ),
            Modo::Apagar(id) => (format!("{CAMINHO}/{id}/apagar"), false, json!({ "retirador": retirador })),
        }
    }
}

/// Palets (não apagados) das OPs.
pub async fn listar_async(raiz: String, ops: Vec<i64>) -> Result<Vec<Palet>, String> {
    em_thread(move || {
        if ops.is_empty() {
            return Ok(Vec::new());
        }
        let lista = ops.iter().map(i64::to_string).collect::<Vec<_>>().join(",");
        Ok(serde_json::from_value(crate::conexao::get_json(&raiz, &format!("{CAMINHO}?ops={lista}"))?)?)
    })
    .await
}

/// Envia o pedido de `FormPalet::pedido`.
pub async fn enviar_async(raiz: String, (caminho, put, corpo): (String, bool, Value)) -> Result<(), String> {
    em_thread(move || {
        if put {
            crate::conexao::put_json(&raiz, &caminho, &corpo)?;
        } else {
            crate::conexao::post_json(&raiz, &caminho, &corpo)?;
        }
        Ok(())
    })
    .await
}

#[cfg(test)]
mod testes {
    use super::*;

    fn palet(id: i64, inicio: usize, fim: usize) -> Palet {
        Palet {
            id,
            op: 1,
            linha: 0,
            cod_produto: 7,
            volume_inicio: inicio,
            volume_fim: fim,
            quant: 0.0,
            retirador_nome: String::new(),
            retirado_em: String::new(),
            alterado_nome: None,
            alterado_em: None,
        }
    }

    #[test]
    fn faixas_e_inicio_padrao() {
        let (a, b) = (palet(1, 1, 36), palet(2, 50, 60));
        let lista = [&a, &b];
        // Sem nenhum fechado, do primeiro.
        assert_eq!(inicio_padrao(&[], 36), 1);
        // Depois do último fechado antes do volume.
        assert_eq!(inicio_padrao(&lista, 45), 37);
        assert_eq!(inicio_padrao(&lista, 70), 61);
        // Um volume não sai duas vezes.
        assert_eq!(conflito(&lista, 30, 40, None).map(|p| p.id), Some(1));
        assert_eq!(conflito(&lista, 37, 49, None).map(|p| p.id), None);
        assert_eq!(conflito(&lista, 40, 50, None).map(|p| p.id), Some(2));
        // Alterando o próprio palet, ele não conta.
        assert_eq!(conflito(&lista, 1, 40, Some(1)).map(|p| p.id), None);
        assert_eq!((a.volumes(), a.contem(36), a.contem(37)), (36, true, false));
    }

    #[test]
    fn le_o_que_o_servidor_devolve() {
        let v = json!([{"id": 3, "op": 1382, "linha": 0, "cod_produto": 77, "volume_inicio": 1, "volume_fim": 36,
            "quant": 3600.0, "produto": "X", "injetora": "MAQUINA 8", "operador_nome": null, "retirador_nome": "Fulano",
            "retirado_em": "2026-12-15T13:04:00Z", "terminal": null, "alterado_nome": null, "alterado_em": null}]);
        let l: Vec<Palet> = serde_json::from_value(v).unwrap();
        assert_eq!((l[0].volume_fim, l[0].volumes()), (36, 36));
    }
}
