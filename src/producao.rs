//! O que está sendo produzido em cada injetora, montado com o que o servidor
//! `biplas_server_claude` já guarda (nada aqui consulta o Trello ou o eGestor direto):
//!
//! - Trello (`/api/trello/listas/em-andamento`): os separadores "MAQUINA N" da
//!   lista "Em andamento" são as injetoras; os cartões abaixo de cada um são o que
//!   está nela, e o título do cartão traz as OPs ("... (OP-1385)").
//! - eGestor (`/api/dados/egestor/producao?abertas=true` e `.../produtos`): itens
//!   de cada OP com a composição (insumos e consumo por peça), peso, unidade e estoque.
//! - Banco próprio (`/api/panorama/parciais`): o realizado parcial de cada linha
//!   de OP lançado no Panorama de Injetados.
//!
//! As contas seguem as do Panorama de Injetados: consumo por peça já com a perda;
//! insumo de mão de obra (categoria "Mão-de-Obra" ou descrição "MO - ...") são
//! horas de máquina; o estoque real é o do sistema menos o que os parciais de
//! todas as OPs em aberto já consumiram (o eGestor só baixa o estoque quando a OP
//! é encerrada).

use std::collections::HashMap;

use anyhow::{Result, bail};
use serde_json::Value;

/// Injetoras do quadro e, se uma foi escolhida, o que está nela.
#[derive(Debug, Clone, Default)]
pub struct Dados {
    /// "MAQUINA 1", "MAQUINA 2"... na ordem do quadro.
    pub maquinas: Vec<String>,
    pub painel: Option<Painel>,
}

/// O que está em produção numa injetora.
#[derive(Debug, Clone, Default)]
pub struct Painel {
    pub ops: Vec<OpMaquina>,
    /// Cartões sem OP no título, OPs que não estão em aberto no eGestor...
    pub avisos: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct OpMaquina {
    pub codigo: i64,
    /// Título do cartão no Trello.
    pub cartao: String,
    pub dt_entrega: String,
    pub itens: Vec<Linha>,
}

/// Uma linha (produto) da OP.
#[derive(Debug, Clone)]
pub struct Linha {
    pub codigo_proprio: String,
    pub descricao: String,
    /// Peso líquido de uma peça (kg), do cadastro. 0 = não cadastrado.
    pub peso_un: f64,
    /// Pedido total da linha (peças).
    pub quant: f64,
    /// Realizado parcial lançado (peças).
    pub feito: f64,
    pub insumos: Vec<Insumo>,
}

#[derive(Debug, Clone)]
pub struct Insumo {
    pub codigo_proprio: String,
    pub descricao: String,
    pub categoria: String,
    pub unidade: String,
    /// Consumo por peça, já com a perda.
    pub consumo_pc: f64,
    /// Consumo para o pedido total da linha.
    pub consumo_op: f64,
    /// Estoque do eGestor. `None` = insumo fora do cadastro.
    pub estoque: Option<f64>,
    /// Consumo do que esta linha já fez (feito parcial × consumo por peça).
    pub consumo_feito: f64,
    /// Estoque do sistema menos o consumo dos parciais de todas as OPs em aberto.
    pub estoque_real: Option<f64>,
    /// Horas de máquina/mão de obra, não material.
    pub mao_de_obra: bool,
}

impl Linha {
    pub fn peso_total(&self) -> f64 {
        self.quant * self.peso_un
    }

    pub fn falta(&self) -> f64 {
        (self.quant - self.feito).max(0.0)
    }

    pub fn tem_mo(&self) -> bool {
        self.insumos.iter().any(|i| i.mao_de_obra)
    }

    fn horas_pc(&self) -> f64 {
        self.insumos.iter().filter(|i| i.mao_de_obra).map(|i| i.consumo_pc).sum()
    }

    /// Horas para produzir o pedido total.
    pub fn horas_total(&self) -> f64 {
        self.quant * self.horas_pc()
    }

    /// Horas para produzir o que falta.
    pub fn horas_restantes(&self) -> f64 {
        self.falta() * self.horas_pc()
    }
}

impl Painel {
    fn linhas(&self) -> impl Iterator<Item = &Linha> {
        self.ops.iter().flat_map(|o| &o.itens)
    }

    pub fn tem_mo(&self) -> bool {
        self.linhas().any(Linha::tem_mo)
    }

    /// Linhas sem MO na composição (o tempo delas não entra no total).
    pub fn linhas_sem_mo(&self) -> usize {
        self.linhas().filter(|l| !l.tem_mo()).count()
    }

    pub fn horas_total(&self) -> f64 {
        self.linhas().map(Linha::horas_total).sum()
    }

    pub fn horas_restantes(&self) -> f64 {
        self.linhas().map(Linha::horas_restantes).sum()
    }
}

// ============================================================== busca ===

/// Busca no servidor em outra thread (a interface não trava).
pub async fn carregar_async(raiz: String, maquina: Option<String>) -> Result<Dados, String> {
    let (tx, rx) = futures::channel::oneshot::channel();
    std::thread::spawn(move || {
        let _ = tx.send(carregar(&raiz, maquina.as_deref()).map_err(|e| format!("{e:#}")));
    });
    rx.await.unwrap_or_else(|_| Err("a busca foi interrompida".into()))
}

fn carregar(raiz: &str, maquina: Option<&str>) -> Result<Dados> {
    let get = |caminho: &str| crate::conexao::get_json(raiz, caminho);
    let lista = get("/api/trello/listas/em-andamento")?;
    let maquinas = maquinas(&lista);
    let Some(maquina) = maquina else { return Ok(Dados { maquinas, painel: None }) };
    let ops = get("/api/dados/egestor/producao?abertas=true")?;
    let produtos = get("/api/dados/egestor/produtos")?;
    let parciais = get("/api/panorama/parciais")?;
    let (Some(ops), Some(produtos), Some(parciais)) = (ops.as_array(), produtos.as_array(), parciais.as_array()) else {
        bail!("o servidor não devolveu listas em OPs, produtos ou parciais");
    };
    let painel = montar(&lista, ops, produtos, parciais, maquina);
    Ok(Dados { maquinas, painel: Some(painel) })
}

// ======================================================== Trello ===

/// Minúsculas, sem acento, só letras e dígitos separados por '-': "Máquina 10" → "maquina-10".
fn slug(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars().flat_map(char::to_lowercase) {
        let c = match c {
            'á' | 'à' | 'â' | 'ã' | 'ä' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'í' | 'ì' | 'î' | 'ï' => 'i',
            'ó' | 'ò' | 'ô' | 'õ' | 'ö' => 'o',
            'ú' | 'ù' | 'û' | 'ü' => 'u',
            'ç' => 'c',
            c => c,
        };
        if c.is_ascii_alphanumeric() {
            out.push(c);
        } else if !out.is_empty() && !out.ends_with('-') {
            out.push('-');
        }
    }
    out.trim_end_matches('-').to_string()
}

/// Cartão separador de injetora: "MAQUINA 1", "Máquina 10"...
fn eh_maquina(nome: &str) -> bool {
    slug(nome).strip_prefix("maquina-").is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

/// Mesmo critério do servidor: números do último "(OP..." do título.
/// "(OP-1215-1216)" → [1215, 1216]; "(OP-NT)" → [].
fn numeros_op(nome: &str) -> Vec<i64> {
    let maiusc = nome.to_uppercase();
    let Some(inicio) = maiusc.rfind("(OP") else { return Vec::new() };
    let resto = &maiusc[inicio + 3..];
    let dentro = resto.split(')').next().unwrap_or(resto);
    dentro.split(|c: char| !c.is_ascii_digit()).filter_map(|n| n.parse().ok()).collect()
}

fn nomes_cartoes(lista: &Value) -> impl Iterator<Item = &str> {
    lista["cartoes"].as_array().into_iter().flatten().filter_map(|c| c["nome"].as_str()).map(str::trim)
}

/// Injetoras da lista "Em andamento", na ordem do quadro.
fn maquinas(lista: &Value) -> Vec<String> {
    let mut v: Vec<String> = Vec::new();
    for nome in nomes_cartoes(lista).filter(|n| eh_maquina(n)) {
        if !v.iter().any(|m| slug(m) == slug(nome)) {
            v.push(nome.to_string());
        }
    }
    v
}

/// Títulos dos cartões que estão abaixo do separador `maquina` (até o próximo separador).
fn cartoes_da_maquina<'a>(lista: &'a Value, maquina: &str) -> Vec<&'a str> {
    let alvo = slug(maquina);
    let mut atual = None;
    let mut out = Vec::new();
    for nome in nomes_cartoes(lista) {
        if eh_maquina(nome) {
            atual = Some(slug(nome));
        } else if atual.as_deref() == Some(alvo.as_str()) {
            out.push(nome);
        }
    }
    out
}

// ======================================================= eGestor ===

pub fn num(v: &Value) -> f64 {
    match v {
        Value::Number(n) => n.as_f64().unwrap_or(0.0),
        Value::String(s) => s.trim().replace(',', ".").parse().unwrap_or(0.0),
        _ => 0.0,
    }
}

fn texto(v: &Value) -> String {
    match v {
        Value::String(s) => s.trim().to_string(),
        Value::Null => String::new(),
        outro => outro.to_string(),
    }
}

fn inteiro(v: &Value) -> Option<i64> {
    v.as_i64().or_else(|| v.as_str()?.trim().parse().ok())
}

/// Insumos dessa categoria são horas de máquina/mão de obra, não material.
fn eh_mao_de_obra(categoria: &str, descricao: &str) -> bool {
    let c = categoria.to_lowercase();
    c.contains("mão") || c.contains("mao") || descricao.trim().to_uppercase().starts_with("MO -")
}

/// Consumo por peça com perda: `qntComPerda` ou `quant × (1 + pPerda%)`.
fn consumo_pc(insumo: &Value) -> f64 {
    let com_perda = num(&insumo["qntComPerda"]);
    if com_perda > 0.0 { com_perda } else { num(&insumo["quant"]) * (1.0 + num(&insumo["pPerda"]) / 100.0) }
}

fn itens(op: &Value) -> &[Value] {
    op["produtos"].as_array().map_or(&[], Vec::as_slice)
}

fn insumos(item: &Value) -> &[Value] {
    item["insumos"].as_array().map_or(&[], Vec::as_slice)
}

/// Realizado parcial por (OP, posição da linha, produto).
type Parciais = HashMap<(i64, usize, i64), f64>;

fn parciais_de(parciais: &[Value]) -> Parciais {
    parciais
        .iter()
        .filter_map(|p| {
            let chave = (inteiro(&p["op"])?, usize::try_from(inteiro(&p["linha"])?).ok()?, inteiro(&p["cod_produto"])?);
            Some((chave, num(&p["realizado"])))
        })
        .collect()
}

fn feito(parciais: &Parciais, op: i64, linha: usize, item: &Value) -> f64 {
    inteiro(&item["codProduto"]).and_then(|cod| parciais.get(&(op, linha, cod))).copied().unwrap_or(0.0)
}

/// Consumo de cada insumo pelos parciais de todas as OPs em aberto.
fn consumo_parcial_global(ops: &[Value], parciais: &Parciais) -> HashMap<i64, f64> {
    let mut total = HashMap::new();
    for op in ops {
        let Some(cod_op) = inteiro(&op["codigo"]) else { continue };
        for (i, item) in itens(op).iter().enumerate() {
            let feito = feito(parciais, cod_op, i, item);
            if feito <= 0.0 {
                continue;
            }
            for ins in insumos(item) {
                if let Some(cod) = inteiro(&ins["codInsumo"]) {
                    *total.entry(cod).or_insert(0.0) += feito * consumo_pc(ins);
                }
            }
        }
    }
    total
}

/// Monta o painel da injetora `maquina` com os dados já lidos do servidor.
pub fn montar(lista: &Value, ops: &[Value], produtos: &[Value], parciais: &[Value], maquina: &str) -> Painel {
    let produtos: HashMap<i64, &Value> = produtos.iter().filter_map(|p| Some((inteiro(&p["codigo"])?, p))).collect();
    let ops_por_codigo: HashMap<i64, &Value> = ops.iter().filter_map(|o| Some((inteiro(&o["codigo"])?, o))).collect();
    let parciais = parciais_de(parciais);
    let consumido = consumo_parcial_global(ops, &parciais);

    let mut painel = Painel::default();
    let cartoes = cartoes_da_maquina(lista, maquina);
    if cartoes.is_empty() {
        painel.avisos.push(format!("Nenhum cartão abaixo de {maquina} na lista \"Em andamento\" do Trello."));
    }
    for cartao in cartoes {
        let numeros = numeros_op(cartao);
        if numeros.is_empty() {
            painel.avisos.push(format!("Cartão sem número de OP no título: {cartao}"));
        }
        for cod_op in numeros {
            if painel.ops.iter().any(|o| o.codigo == cod_op) {
                continue;
            }
            let Some(op) = ops_por_codigo.get(&cod_op) else {
                painel.avisos.push(format!("OP {cod_op} não está em aberto no eGestor (cartão: {cartao})"));
                continue;
            };
            let itens = itens(op)
                .iter()
                .enumerate()
                .map(|(i, item)| {
                    let quant = num(&item["quant"]);
                    let feito = feito(&parciais, cod_op, i, item);
                    let cad = inteiro(&item["codProduto"]).and_then(|c| produtos.get(&c));
                    let insumos = insumos(item)
                        .iter()
                        .map(|ins| {
                            let cod = inteiro(&ins["codInsumo"]);
                            let cad_ins = cod.and_then(|c| produtos.get(&c));
                            let categoria = texto(&ins["categoria"]);
                            let descricao = cad_ins.map(|p| texto(&p["descricao"])).filter(|d| !d.is_empty());
                            let descricao = descricao.unwrap_or_else(|| texto(&ins["descricao"]));
                            let mao_de_obra = eh_mao_de_obra(&categoria, &descricao);
                            let pc = consumo_pc(ins);
                            let estoque = cad_ins.map(|p| num(&p["estoque"]));
                            let consumido = cod.and_then(|c| consumido.get(&c)).copied().unwrap_or(0.0);
                            Insumo {
                                codigo_proprio: texto(&ins["codigoProprio"]),
                                descricao,
                                categoria,
                                unidade: cad_ins.map(|p| texto(&p["unidadeTributada"])).unwrap_or_default(),
                                consumo_pc: pc,
                                consumo_op: quant * pc,
                                estoque,
                                consumo_feito: feito * pc,
                                estoque_real: estoque.map(|e| e - consumido),
                                mao_de_obra,
                            }
                        })
                        .collect();
                    Linha {
                        codigo_proprio: texto(&item["codigoProprio"]),
                        descricao: texto(&item["descricao"]),
                        peso_un: cad.map_or(0.0, |p| num(&p["pesoLiquido"])),
                        quant,
                        feito,
                        insumos,
                    }
                })
                .collect();
            painel.ops.push(OpMaquina {
                codigo: cod_op,
                cartao: cartao.to_string(),
                dt_entrega: texto(&op["dtEntrega"]),
                itens,
            });
        }
    }
    painel
}

// ===================================================== formatação ===

/// Número no formato brasileiro, com até `casas` decimais (sem zeros à direita):
/// 140000 → "140.000"; 0.0043349 com 6 → "0,004335".
pub fn numero(v: f64, casas: usize) -> String {
    let s = format!("{:.*}", casas, v.abs());
    let (int, dec) = s.split_once('.').unwrap_or((&s, ""));
    let dec = dec.trim_end_matches('0');
    let mut milhar = String::new();
    for (i, c) in int.chars().enumerate() {
        if i > 0 && (int.len() - i) % 3 == 0 {
            milhar.push('.');
        }
        milhar.push(c);
    }
    let negativo = v < 0.0 && (int.bytes().any(|b| b != b'0') || !dec.is_empty());
    let sinal = if negativo { "-" } else { "" };
    if dec.is_empty() { format!("{sinal}{milhar}") } else { format!("{sinal}{milhar},{dec}") }
}

/// Horas em "12h 05min".
pub fn duracao(horas: f64) -> String {
    let min = (horas.max(0.0) * 60.0).round() as u64;
    match (min / 60, min % 60) {
        (0, m) => format!("{m}min"),
        (h, m) => format!("{h}h {m:02}min"),
    }
}

/// "2026-11-24" → "24/11/2026".
pub fn data(iso: &str) -> String {
    match iso.get(..10).map(|d| d.split('-').collect::<Vec<_>>()).as_deref() {
        Some([a, m, d]) => format!("{d}/{m}/{a}"),
        _ => iso.to_string(),
    }
}

#[cfg(test)]
mod testes {
    use serde_json::json;

    use super::*;

    fn lista() -> Value {
        json!({"cartoes": [
            {"nome": "MAQUINA 1"},
            {"nome": "PASSADOR (PV-771) (OP: 1385)"},
            {"nome": "Máquina 2"},
            {"nome": "TUBO (OP-1390-1391)"},
            {"nome": "SEM OP (OP-NT)"},
            {"nome": "MAQUINA 10"},
        ]})
    }

    #[test]
    fn injetoras_e_cartoes_vem_dos_separadores() {
        let l = lista();
        assert_eq!(maquinas(&l), ["MAQUINA 1", "Máquina 2", "MAQUINA 10"]);
        assert_eq!(cartoes_da_maquina(&l, "MAQUINA 2"), ["TUBO (OP-1390-1391)", "SEM OP (OP-NT)"]);
        assert!(cartoes_da_maquina(&l, "MAQUINA 10").is_empty());
        assert_eq!(numeros_op("PASSADOR (PV-771) (OP: 1385)"), [1385]);
        assert_eq!(numeros_op("TUBO (OP-1390-1391)"), [1390, 1391]);
        assert!(numeros_op("SEM OP (OP-NT)").is_empty());
    }

    #[test]
    fn monta_consumos_estoque_real_e_tempo() {
        // OP 1390: 1000 peças, 200 feitas. MP 0,05 kg/pç (+10% de perda), MO 0,01 h/pç.
        // OP 9: outra máquina, 100 feitas, usa a mesma MP 0,1 kg/pç.
        let ops = [
            json!({"codigo": 1390, "dtEntrega": "2026-12-01", "produtos": [{
                "codProduto": 1, "codigoProprio": "2000001", "descricao": "TUBO", "quant": 1000,
                "insumos": [
                    {"codInsumo": 50, "descricao": "PP", "categoria": "MP", "quant": "0.05", "pPerda": "10"},
                    {"codInsumo": 60, "descricao": "MO - HORA MAQUINA", "categoria": "Mão-de-Obra", "qntComPerda": 0.01},
                ]
            }]}),
            json!({"codigo": 9, "produtos": [{"codProduto": 2, "quant": 500,
                "insumos": [{"codInsumo": 50, "categoria": "MP", "quant": 0.1}]}]}),
        ];
        let produtos = [
            json!({"codigo": 1, "pesoLiquido": 0.05, "estoque": 0}),
            json!({"codigo": 50, "descricao": "POLIPROPILENO", "unidadeTributada": "KG", "estoque": 100}),
        ];
        let parciais = [
            json!({"op": 1390, "linha": 0, "cod_produto": 1, "realizado": 200}),
            json!({"op": 9, "linha": 0, "cod_produto": 2, "realizado": 100}),
            json!({"op": 1390, "linha": 0, "cod_produto": 999, "realizado": 7}),
        ];
        let p = montar(&lista(), &ops, &produtos, &parciais, "MAQUINA 2");

        assert_eq!(p.ops.iter().map(|o| o.codigo).collect::<Vec<_>>(), [1390]);
        assert_eq!(p.avisos.len(), 2, "OP 1391 fora das abertas e cartão sem OP: {:?}", p.avisos);
        let l = &p.ops[0].itens[0];
        assert_eq!((l.quant, l.feito, l.falta()), (1000.0, 200.0, 800.0));
        assert!((l.peso_total() - 50.0).abs() < 1e-9);

        let mp = &l.insumos[0];
        assert_eq!((mp.descricao.as_str(), mp.unidade.as_str(), mp.mao_de_obra), ("POLIPROPILENO", "KG", false));
        assert!((mp.consumo_pc - 0.055).abs() < 1e-12);
        assert!((mp.consumo_op - 55.0).abs() < 1e-9);
        assert!((mp.consumo_feito - 11.0).abs() < 1e-9);
        // 100 − (200 × 0,055 + 100 × 0,1) = 79
        assert!((mp.estoque_real.unwrap() - 79.0).abs() < 1e-9);

        let mo = &l.insumos[1];
        assert!(mo.mao_de_obra && mo.estoque.is_none());
        assert!((p.horas_total() - 10.0).abs() < 1e-9);
        assert!((p.horas_restantes() - 8.0).abs() < 1e-9);
        assert!(p.tem_mo() && p.linhas_sem_mo() == 0);
    }

    #[test]
    fn maquina_sem_cartoes_avisa() {
        let p = montar(&lista(), &[], &[], &[], "MAQUINA 10");
        assert!(p.ops.is_empty() && p.avisos.len() == 1 && !p.tem_mo());
    }

    #[test]
    fn formata_numeros_e_horas() {
        assert_eq!(numero(140000.0, 0), "140.000");
        assert_eq!(numero(1234.5, 3), "1.234,5");
        assert_eq!(numero(0.0043349, 6), "0,004335");
        assert_eq!(numero(-12.25, 2), "-12,25");
        assert_eq!(numero(-0.0001, 2), "0");
        assert_eq!(duracao(127.8), "127h 48min");
        assert_eq!(duracao(0.5), "30min");
        assert_eq!(data("2026-12-01"), "01/12/2026");
    }
}

