//! Documentos assinados de cada OP (só no terminal de Injeção), um botão grande para cada:
//!
//! - **CHECKLIST SETUP**: a "CheckList Setup" dos Dados P/ OP dos produtos da
//!   OP. Responde os itens, assina e conclui (`/api/terminal-op/checklist-setup`).
//! - **FIQI**: a FIQI dos Dados P/ OP. Não tem itens: a assinatura registra que
//!   alguém verificou (`/api/terminal-op/fiqi-assinada`).
//! - **VERIFICAÇÃO DE QUALIDADE** de um volume lançado (pelo menu do volume):
//!   responde a CheckList Criticidade, confere a FIQI, assina e conclui
//!   (`/api/terminal-op/volume-verificado`).
//!
//! A assinatura é a tag RFID de alguém com um dos cargos que podem assinar
//! aquele documento (Configurações > Gerir permissões). O servidor confere tudo
//! de novo ao concluir. Concluído, fica salvo e só dá para ver.

use std::collections::HashMap;

use anyhow::Result;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::{
    permissoes,
    producao::{Checklist, Fiqi},
};

/// Qual documento da OP.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Doc {
    Setup,
    Fiqi,
    /// Verificação de qualidade de um volume.
    Qualidade,
}

/// Volume de um item da OP.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Vol {
    /// Posição do item na OP (0 = primeiro).
    pub linha: usize,
    pub cod_produto: i64,
    /// Número do volume no item (1 = primeiro lançado).
    pub n: usize,
}

/// (documento, OP, id da checklist ou da FIQI, volume). A verificação de
/// qualidade é por volume (id 0); os outros documentos não têm volume.
pub type Chave = (Doc, i64, i64, Option<Vol>);

impl Doc {
    pub const TODOS: [Doc; 3] = [Doc::Setup, Doc::Fiqi, Doc::Qualidade];

    fn caminho(self) -> &'static str {
        match self {
            Doc::Setup => "/api/terminal-op/checklist-setup",
            Doc::Fiqi => "/api/terminal-op/fiqi-assinada",
            Doc::Qualidade => "/api/terminal-op/volume-verificado",
        }
    }

    /// Texto do botão grande.
    pub fn titulo(self) -> &'static str {
        match self {
            Doc::Setup => "CHECKLIST SETUP",
            Doc::Fiqi => "FIQI",
            Doc::Qualidade => "VERIFICAÇÃO DE QUALIDADE",
        }
    }

    /// Regra das permissões com os cargos que podem assinar.
    pub fn regra(self) -> &'static str {
        match self {
            Doc::Setup => permissoes::ASSINAR_SETUP,
            Doc::Fiqi => permissoes::ASSINAR_FIQI,
            Doc::Qualidade => permissoes::ASSINAR_QUALIDADE,
        }
    }
}

/// Documento concluído (assinado), como o servidor devolve.
#[derive(Debug, Clone, Deserialize)]
pub struct Preenchida {
    pub op: i64,
    #[serde(alias = "checklist_id", alias = "fiqi_id")]
    pub doc_id: i64,
    #[serde(alias = "checklist_nome", alias = "fiqi_nome")]
    pub nome: String,
    #[serde(alias = "checklist_versao", alias = "fiqi_versao")]
    pub versao: i64,
    /// Só da Checklist Setup.
    #[serde(default)]
    pub respostas: Vec<RespostaSalva>,
    #[serde(default)]
    pub observacoes: String,
    pub injetora: Option<String>,
    pub operador_nome: Option<String>,
    pub assinado_nome: String,
    #[serde(default)]
    pub assinado_cargos: Vec<String>,
    /// RFC 3339 (UTC).
    pub assinado_em: String,
    pub concluido_em: String,
    pub terminal: Option<String>,
    /// Só da verificação de qualidade: o volume verificado.
    #[serde(skip)]
    pub vol: Option<Vol>,
    #[serde(default)]
    pub volume_quant: Option<f64>,
}

impl Preenchida {
    pub fn chave(&self, doc: Doc) -> Chave {
        (doc, self.op, self.doc_id, self.vol)
    }
}

/// Lê o que o servidor devolve. A verificação de qualidade tem checklist e
/// FIQI (cada uma opcional) e o volume: o nome e a versão mostrados são os da
/// checklist (ou da FIQI, sem checklist) e o id fica 0.
fn ler(doc: Doc, mut v: Value) -> Result<Preenchida> {
    let mut vol = None;
    if doc == Doc::Qualidade
        && let Some(o) = v.as_object_mut()
    {
        let tirar = |o: &mut serde_json::Map<String, Value>, k: &str| o.remove(k).filter(|x| !x.is_null());
        let (cn, cv) = (tirar(o, "checklist_nome"), tirar(o, "checklist_versao"));
        let (fnome, fv) = (tirar(o, "fiqi_nome"), tirar(o, "fiqi_versao"));
        tirar(o, "checklist_id");
        tirar(o, "fiqi_id");
        let tem_checklist = cn.is_some();
        o.insert("doc_id".into(), 0.into());
        o.insert("nome".into(), cn.or(fnome).unwrap_or_else(|| "".into()));
        o.insert("versao".into(), if tem_checklist { cv } else { fv }.unwrap_or_else(|| 0.into()));
        let num = |k: &str| o.get(k).and_then(Value::as_i64);
        vol = match (num("linha"), num("cod_produto"), num("volume")) {
            (Some(l), Some(c), Some(n)) => Some(Vol { linha: usize::try_from(l)?, cod_produto: c, n: usize::try_from(n)? }),
            _ => anyhow::bail!("verificação sem o volume"),
        };
    }
    let mut p: Preenchida = serde_json::from_value(v)?;
    p.vol = vol;
    Ok(p)
}

#[derive(Debug, Clone, Deserialize)]
pub struct RespostaSalva {
    pub descricao: String,
    pub resposta: String,
}

/// Quem assinou (a tag passou e a pessoa tem um dos cargos).
#[derive(Debug, Clone)]
pub struct Assinatura {
    pub tag: String,
    pub nome: String,
    /// Nomes dos cargos dela que permitem assinar.
    pub cargos: String,
    /// RFC 3339.
    pub em: String,
}

/// O que está sendo assinado.
#[derive(Debug, Clone)]
pub enum Conteudo {
    Setup(Checklist),
    Fiqi(Fiqi),
    /// Verificação de qualidade do volume: a CheckList Criticidade e a FIQI do
    /// produto (cada uma, se houver).
    Qualidade {
        vol: Vol,
        /// Peças no volume.
        quant: f64,
        /// "código · descrição".
        produto: String,
        checklist: Option<Box<Checklist>>,
        fiqi: Option<Box<Fiqi>>,
    },
}

impl Conteudo {
    /// Checklist com itens para responder.
    pub fn checklist(&self) -> Option<&Checklist> {
        match self {
            Conteudo::Setup(c) => Some(c),
            Conteudo::Qualidade { checklist, .. } => checklist.as_deref(),
            Conteudo::Fiqi(_) => None,
        }
    }

    pub fn fiqi(&self) -> Option<&Fiqi> {
        match self {
            Conteudo::Fiqi(f) => Some(f),
            Conteudo::Qualidade { fiqi, .. } => fiqi.as_deref(),
            Conteudo::Setup(_) => None,
        }
    }
}

/// Documento sendo preenchido/assinado (fica guardado se fechar sem concluir).
#[derive(Debug, Clone)]
pub struct Formulario {
    pub op: i64,
    pub conteudo: Conteudo,
    /// Resposta de cada item da checklist, na ordem (vazio na FIQI).
    pub respostas: Vec<Option<String>>,
    pub observacoes: String,
    pub assinatura: Option<Assinatura>,
    /// Esperando a tag de quem vai assinar.
    pub assinando: bool,
    /// Conferindo a tag passada.
    pub conferindo: bool,
    pub salvando: bool,
    /// Último aviso (assinatura recusada, erro ao concluir...): (erro?, texto).
    pub aviso: Option<(bool, String)>,
}

impl Formulario {
    pub fn novo(op: i64, conteudo: Conteudo) -> Self {
        let itens = conteudo.checklist().map_or(0, |c| c.itens.len());
        Self {
            op,
            conteudo,
            respostas: vec![None; itens],
            observacoes: String::new(),
            assinatura: None,
            assinando: false,
            conferindo: false,
            salvando: false,
            aviso: None,
        }
    }

    /// O documento mudou na Qualidade (outra versão ou outros itens)?
    pub fn mudou_na_qualidade(&self, novo: &Conteudo) -> bool {
        let checklist = |c: &Conteudo| c.checklist().map(|c| (c.id, c.versao, c.itens.clone()));
        let fiqi = |c: &Conteudo| c.fiqi().map(|f| (f.id, f.versao));
        std::mem::discriminant(&self.conteudo) != std::mem::discriminant(novo)
            || checklist(&self.conteudo) != checklist(novo)
            || fiqi(&self.conteudo) != fiqi(novo)
    }

    /// Itens ainda sem resposta.
    pub fn faltam(&self) -> usize {
        self.respostas.iter().filter(|r| r.is_none()).count()
    }

    /// Responde um item. Mudar o que já foi assinado tira a assinatura.
    pub fn responder(&mut self, item: usize, resposta: String) {
        let Some(r) = self.respostas.get_mut(item) else { return };
        if r.as_ref() == Some(&resposta) {
            return;
        }
        *r = Some(resposta);
        self.mudou();
    }

    pub fn observar(&mut self, texto: String) {
        self.observacoes = texto;
        self.mudou();
    }

    fn mudou(&mut self) {
        if self.assinatura.take().is_some() {
            self.aviso = Some((true, "Mudou depois de assinado: assine de novo.".into()));
        }
    }

    pub fn pode_concluir(&self) -> bool {
        self.faltam() == 0 && self.assinatura.is_some() && !self.salvando
    }

    /// Corpo do `POST` (só com tudo respondido e assinado).
    pub fn corpo(&self, injetora: Option<&str>, operador: Option<(&str, &str)>) -> Option<Value> {
        let a = self.assinatura.as_ref()?;
        let mut corpo = json!({
            "op": self.op,
            "observacoes": self.observacoes.trim(),
            "injetora": injetora,
            "operador": operador.map(|(nome, cpf)| json!({ "nome": nome, "cpf": cpf })),
            "assinatura": { "tag": a.tag, "em": a.em },
        });
        if let Some(c) = self.conteudo.checklist() {
            let respostas: Option<Vec<Value>> = c
                .itens
                .iter()
                .zip(&self.respostas)
                .map(|(i, r)| Some(json!({ "item_id": i.id, "resposta": r.as_ref()? })))
                .collect();
            corpo["checklist_id"] = c.id.into();
            corpo["checklist_versao"] = c.versao.into();
            corpo["respostas"] = respostas?.into();
        }
        if let Some(f) = self.conteudo.fiqi() {
            corpo["fiqi_id"] = f.id.into();
            corpo["fiqi_versao"] = f.versao.into();
        }
        if let Conteudo::Qualidade { vol, quant, produto, .. } = &self.conteudo {
            corpo["linha"] = vol.linha.into();
            corpo["cod_produto"] = vol.cod_produto.into();
            corpo["volume"] = vol.n.into();
            corpo["volume_quant"] = (*quant).into();
            corpo["produto"] = produto.as_str().into();
        }
        Some(corpo)
    }
}

// ========================================================= servidor ===

pub(crate) fn em_thread<T: Send + 'static>(f: impl FnOnce() -> Result<T> + Send + 'static) -> impl Future<Output = Result<T, String>> {
    let (tx, rx) = futures::channel::oneshot::channel();
    std::thread::spawn(move || {
        let _ = tx.send(f().map_err(|e| format!("{e:#}")));
    });
    async move { rx.await.unwrap_or_else(|_| Err("interrompido".into())) }
}

/// Já concluídos das OPs (só do documento `doc`).
pub async fn listar_async(raiz: String, doc: Doc, ops: Vec<i64>) -> Result<HashMap<Chave, Preenchida>, String> {
    em_thread(move || {
        if ops.is_empty() {
            return Ok(HashMap::new());
        }
        let lista = ops.iter().map(i64::to_string).collect::<Vec<_>>().join(",");
        let v = crate::conexao::get_json(&raiz, &format!("{}?ops={lista}", doc.caminho()))?;
        let lista: Vec<Value> = serde_json::from_value(v)?;
        lista.into_iter().map(|v| ler(doc, v).map(|p| (p.chave(doc), p))).collect()
    })
    .await
}

/// Grava o documento concluído.
pub async fn concluir_async(raiz: String, doc: Doc, corpo: Value) -> Result<Preenchida, String> {
    em_thread(move || ler(doc, crate::conexao::post_json(&raiz, doc.caminho(), &corpo)?)).await
}

/// "2026-12-15T13:04:00Z" → "15/12/2026 10:04" (hora daqui).
pub fn data_hora(rfc3339: &str) -> String {
    chrono::DateTime::parse_from_rfc3339(rfc3339)
        .map(|d| d.with_timezone(&chrono::Local).format("%d/%m/%Y %H:%M").to_string())
        .unwrap_or_else(|_| rfc3339.to_string())
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::producao::ItemChecklist;

    fn form() -> Formulario {
        let item = |id, d: &str| ItemChecklist { id, descricao: d.into(), opcoes: vec!["Sim".into(), "Não".into()] };
        let c = Checklist { id: 3, versao: 2, itens: vec![item(1, "Molde limpo?"), item(7, "Água ligada?")], ..Checklist::default() };
        Formulario::novo(1382, Conteudo::Setup(c))
    }

    fn assinar(f: &mut Formulario) {
        f.assinatura = Some(Assinatura { tag: "abc".into(), nome: "Fulano".into(), cargos: "PPCP".into(), em: "x".into() });
    }

    #[test]
    fn so_conclui_com_tudo_respondido_e_assinado() {
        let mut f = form();
        assert_eq!(f.faltam(), 2);
        f.responder(0, "Sim".into());
        f.responder(1, "Não".into());
        assert!(!f.pode_concluir(), "falta a assinatura");
        assert!(f.corpo(None, None).is_none());
        assinar(&mut f);
        assert!(f.pode_concluir());
        let c = f.corpo(Some("MAQUINA 8"), Some(("João", "123"))).unwrap();
        assert_eq!(c["respostas"][1], json!({"item_id": 7, "resposta": "Não"}));
        assert_eq!(c["checklist_versao"], 2);
        assert_eq!(c["assinatura"]["tag"], "abc");
    }

    #[test]
    fn fiqi_so_precisa_da_assinatura() {
        let fiqi = Fiqi { id: 8, versao: 3, nome: "Tampa".into(), encontrada: true, ..Fiqi::default() };
        let mut f = Formulario::novo(1382, Conteudo::Fiqi(fiqi.clone()));
        assert!(!f.pode_concluir());
        assinar(&mut f);
        assert!(f.pode_concluir(), "sem itens para responder");
        let c = f.corpo(None, None).unwrap();
        assert_eq!((c["fiqi_id"].as_i64(), c["fiqi_versao"].as_i64()), (Some(8), Some(3)));
        assert!(c.get("respostas").is_none());
        assert!(!f.mudou_na_qualidade(&Conteudo::Fiqi(fiqi.clone())));
        assert!(f.mudou_na_qualidade(&Conteudo::Fiqi(Fiqi { versao: 4, ..fiqi })));
    }

    #[test]
    fn mudar_depois_de_assinar_tira_a_assinatura() {
        let mut f = form();
        f.responder(0, "Sim".into());
        f.responder(1, "Sim".into());
        assinar(&mut f);
        f.responder(1, "Sim".into());
        assert!(f.assinatura.is_some(), "mesma resposta não muda nada");
        f.responder(1, "Não".into());
        assert!(f.assinatura.is_none());
        assinar(&mut f);
        f.observar("molde trocado".into());
        assert!(f.assinatura.is_none());
    }

    #[test]
    fn le_o_que_o_servidor_devolve() {
        let v = json!([{"id": 5, "op": 1382, "checklist_id": 3, "checklist_nome": "Setup", "checklist_versao": 2,
            "respostas": [{"item_id": 1, "descricao": "Molde limpo?", "opcoes": ["Sim"], "resposta": "Sim"}],
            "observacoes": "", "injetora": "MAQUINA 8", "operador_nome": null, "assinado_nome": "Fulano",
            "assinado_cargos": ["PPCP"], "assinado_em": "2026-12-15T13:04:00Z", "concluido_em": "2026-12-15T13:05:00Z",
            "terminal": "PC1"}]);
        let l: Vec<Preenchida> = serde_json::from_value(v).unwrap();
        assert_eq!(l[0].respostas[0].resposta, "Sim");
        assert_eq!((l[0].doc_id, l[0].versao), (3, 2));
        let v = json!({"id": 1, "op": 1382, "fiqi_id": 8, "fiqi_nome": "Tampa", "fiqi_versao": 3, "observacoes": "",
            "injetora": null, "operador_nome": null, "assinado_nome": "Fulano", "assinado_cargos": ["Inspetor"],
            "assinado_em": "2026-12-15T13:04:00Z", "concluido_em": "2026-12-15T13:05:00Z", "terminal": null});
        let p: Preenchida = serde_json::from_value(v).unwrap();
        assert_eq!((p.doc_id, p.nome.as_str(), p.versao), (8, "Tampa", 3));
        assert!(p.respostas.is_empty());
        let v = json!({"id": 1, "op": 1382, "linha": 1, "cod_produto": 77, "volume": 4, "volume_quant": 50.0,
            "checklist_id": null, "checklist_nome": null, "checklist_versao": null, "respostas": [],
            "fiqi_id": 8, "fiqi_nome": "Tampa", "fiqi_versao": 3, "observacoes": "", "injetora": null,
            "operador_nome": null, "assinado_nome": "Fulano", "assinado_cargos": ["Inspetor"],
            "assinado_em": "2026-12-15T13:04:00Z", "concluido_em": "2026-12-15T13:05:00Z", "terminal": null});
        let p = ler(Doc::Qualidade, v).unwrap();
        assert_eq!(p.chave(Doc::Qualidade), (Doc::Qualidade, 1382, 0, Some(Vol { linha: 1, cod_produto: 77, n: 4 })));
        assert_eq!((p.nome.as_str(), p.versao), ("Tampa", 3));
    }
}
