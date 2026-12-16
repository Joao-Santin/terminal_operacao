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
//! - Dados P/ OP (`/api/panorama/dados-op`, só no terminal de Injeção): o que a
//!   Qualidade cadastrou no Panorama para cada produto (criticidade, checklists,
//!   FIQI, volume e atenções). Casa com a linha da OP pelo código do produto.
//!
//! As contas seguem as do Panorama de Injetados: consumo por peça já com a perda;
//! insumo de mão de obra (categoria "Mão-de-Obra" ou descrição "MO - ...") são
//! horas de máquina; o estoque real é o do sistema menos o que os parciais de
//! todas as OPs em aberto já consumiram (o eGestor só baixa o estoque quando a OP
//! é encerrada).

use std::collections::{HashMap, HashSet};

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
    /// Títulos dos cartões do Trello abaixo do separador da injetora, na ordem do quadro.
    pub cartoes: Vec<String>,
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
    /// Código do produto no eGestor.
    pub cod_produto: Option<i64>,
    pub codigo_proprio: String,
    pub descricao: String,
    /// Peso líquido de uma peça (kg), do cadastro. 0 = não cadastrado.
    pub peso_un: f64,
    /// Pedido total da linha (peças).
    pub quant: f64,
    /// Realizado parcial lançado (peças).
    pub feito: f64,
    pub insumos: Vec<Insumo>,
    pub dados_op: SituacaoDadosOp,
    /// Volumes lançados no realizado parcial (do mais antigo ao mais novo).
    pub volumes: Vec<Volume>,
    /// Números dos volumes (1 = primeiro) já retirados em palets fechados (Injeção).
    pub retirados: HashSet<usize>,
}

/// Se o produto da linha tem Dados P/ OP.
#[derive(Debug, Clone, Default, PartialEq)]
pub enum SituacaoDadosOp {
    /// Não foram buscados (outro tipo de terminal) ou a busca falhou (há um aviso no painel).
    #[default]
    SemBusca,
    /// A Qualidade não cadastrou este produto.
    SemCadastro,
    Cadastrado(Box<DadosOp>),
}

/// Dados P/ OP de um produto, já com os nomes no lugar dos códigos.
#[derive(Debug, Clone, PartialEq)]
pub struct DadosOp {
    /// 1 a 6.
    pub criticidade: i64,
    pub checklist_criticidade: Option<Checklist>,
    pub checklist_setup: Option<Checklist>,
    pub fiqi: Option<Fiqi>,
    /// Produto usado como volume (caixa, saco...): "código · descrição".
    pub tipo_volume: String,
    /// Peças por volume.
    pub qtd_volume: f64,
    pub atencoes: String,
}

/// Checklist de inspeção (tela Qualidade do Panorama), só para ler.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Checklist {
    pub id: i64,
    pub nome: String,
    pub descricao: String,
    /// Níveis de criticidade em que é chamada.
    pub criticidades: Vec<i64>,
    pub itens: Vec<ItemChecklist>,
    pub versao: i64,
    /// "2026-12-10T..." (vazio = não informado).
    pub atualizado_em: String,
    pub atualizado_por: String,
    /// `false` = o Dados P/ OP aponta para uma checklist que não veio do servidor.
    pub encontrada: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ItemChecklist {
    /// Não muda quando a checklist é editada (as respostas apontam para ele).
    pub id: i64,
    pub descricao: String,
    /// Respostas possíveis (ex.: Sim, Não, Não aplica).
    pub opcoes: Vec<String>,
}

/// FIQI - Ficha de Inspeção de Qualidade Individual, só para ler.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Fiqi {
    pub id: i64,
    pub nome: String,
    pub operacao: String,
    /// "código · descrição" de cada ferramenta (produtos do eGestor).
    pub ferramentas: Vec<String>,
    pub inspecao: String,
    pub observacoes: String,
    pub anexos: Vec<Anexo>,
    pub versao: i64,
    pub atualizado_em: String,
    pub atualizado_por: String,
    /// `false` = o Dados P/ OP aponta para uma FIQI que não veio do servidor.
    pub encontrada: bool,
}

/// Arquivo da FIQI (foto, desenho, PDF). Os bytes vêm de `/api/panorama/fiqi/anexos/{id}`.
#[derive(Debug, Clone, PartialEq)]
pub struct Anexo {
    pub id: i64,
    pub nome: String,
    /// Tipo MIME ("image/jpeg", "application/pdf"...).
    pub tipo: String,
    pub descricao: String,
}

impl Anexo {
    pub fn eh_imagem(&self) -> bool {
        self.tipo.starts_with("image/")
    }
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
    /// Peças dos volumes retirados em palets.
    pub fn retirado(&self) -> f64 {
        self.volumes.iter().enumerate().filter(|(i, _)| self.retirados.contains(&(i + 1))).map(|(_, v)| v.quant).sum()
    }

    /// Volumes lançados ainda na máquina (não retirados em palet).
    pub fn volumes_em_maquina(&self) -> usize {
        (1..=self.volumes.len()).filter(|n| !self.retirados.contains(n)).count()
    }

    /// Feito parcial menos o que já saiu em palets.
    pub fn em_maquina(&self) -> f64 {
        (self.feito - self.retirado()).max(0.0)
    }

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

    /// Criticidade dos Dados P/ OP (`None` = sem cadastro).
    pub fn criticidade(&self) -> Option<i64> {
        match &self.dados_op {
            SituacaoDadosOp::Cadastrado(d) => Some(d.criticidade),
            _ => None,
        }
    }

    /// Quantos volumes a linha terá no fim: pedido ÷ peças por volume (dos Dados
    /// P/ OP ou, sem eles, a do último volume lançado), arredondado para cima;
    /// nunca menos que os já lançados.
    pub fn volumes_previstos(&self) -> usize {
        let qtd = match &self.dados_op {
            SituacaoDadosOp::Cadastrado(d) if d.qtd_volume > 0.0 => Some(d.qtd_volume),
            _ => self.volumes.last().map(|v| v.quant).filter(|&q| q > 0.0),
        };
        let previstos = qtd.map_or(0, |q| (self.quant / q).ceil().max(0.0) as usize);
        previstos.max(self.volumes.len())
    }

    /// Horas do que já foi feito (feito parcial).
    pub fn horas_feitas(&self) -> f64 {
        self.feito.min(self.quant).max(0.0) * self.horas_pc()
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
/// `com_dados_op`: traz também os Dados P/ OP de cada produto.
pub async fn carregar_async(raiz: String, maquina: Option<String>, com_dados_op: bool) -> Result<Dados, String> {
    let (tx, rx) = futures::channel::oneshot::channel();
    std::thread::spawn(move || {
        let _ = tx.send(carregar(&raiz, maquina.as_deref(), com_dados_op).map_err(|e| format!("{e:#}")));
    });
    rx.await.unwrap_or_else(|_| Err("a busca foi interrompida".into()))
}

fn carregar(raiz: &str, maquina: Option<&str>, com_dados_op: bool) -> Result<Dados> {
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
    // Sem os Dados P/ OP a produção continua na tela, com um aviso.
    let (cadastros, erro) = match com_dados_op.then(|| buscar_cadastros(raiz)) {
        None => (None, None),
        Some(Ok(c)) => (Some(c), None),
        Some(Err(e)) => (None, Some(format!("Não consegui buscar os Dados P/ OP: {e:#}"))),
    };
    let mut painel = montar(&lista, ops, produtos, parciais, cadastros.as_ref(), maquina);
    painel.avisos.extend(erro);
    buscar_volumes(raiz, &mut painel);
    Ok(Dados { maquinas, painel: Some(painel) })
}

/// Listas da tela Qualidade do Panorama, como o servidor as devolve.
pub struct Cadastros {
    dados_op: Vec<Value>,
    checklists: Vec<Value>,
    fiqi: Vec<Value>,
}

fn buscar_cadastros(raiz: &str) -> Result<Cadastros> {
    let lista = |caminho: &str| match crate::conexao::get_json(raiz, caminho)? {
        Value::Array(v) => Ok(v),
        _ => bail!("o servidor não devolveu uma lista em {caminho}"),
    };
    Ok(Cadastros {
        dados_op: lista("/api/panorama/dados-op")?,
        checklists: lista("/api/panorama/checklists")?,
        fiqi: lista("/api/panorama/fiqi")?,
    })
}

impl Cadastros {
    /// Dados P/ OP do produto (cada produto está em no máximo um registro).
    fn do_produto(&self, cod: i64, produtos: &HashMap<i64, &Value>) -> SituacaoDadosOp {
        let tem = |d: &&Value| d["produtos"].as_array().is_some_and(|p| p.iter().any(|c| inteiro(c) == Some(cod)));
        let Some(d) = self.dados_op.iter().find(tem) else { return SituacaoDadosOp::SemCadastro };
        // `None` = nada escolhido no cadastro.
        let checklist = |id: &Value| {
            let id = inteiro(id)?;
            Some(match self.checklists.iter().find(|x| inteiro(&x["id"]) == Some(id)) {
                Some(c) => checklist(c),
                None => Checklist { id, nome: format!("nº {id}"), ..Checklist::default() },
            })
        };
        let fiqi = |id: &Value| {
            let id = inteiro(id)?;
            Some(match self.fiqi.iter().find(|x| inteiro(&x["id"]) == Some(id)) {
                Some(f) => fiqi(f, produtos),
                None => Fiqi { id, nome: format!("nº {id}"), ..Fiqi::default() },
            })
        };
        let volume = inteiro(&d["tipo_volume"]).unwrap_or_default();
        let tipo_volume = match produtos.get(&volume) {
            Some(p) => {
                let (codigo, descricao) = (texto(&p["codigoProprio"]), texto(&p["descricao"]));
                if codigo.is_empty() { descricao } else { format!("{codigo} · {descricao}") }
            }
            None => format!("Produto {volume}"),
        };
        SituacaoDadosOp::Cadastrado(Box::new(DadosOp {
            criticidade: inteiro(&d["criticidade"]).unwrap_or_default(),
            checklist_criticidade: checklist(&d["checklist_criticidade"]),
            checklist_setup: checklist(&d["checklist_setup"]),
            fiqi: fiqi(&d["fiqi"]),
            tipo_volume,
            qtd_volume: num(&d["qtd_volume"]),
            atencoes: texto(&d["atencoes"]).replace('\r', ""),
        }))
    }
}

fn lista_de(v: &Value) -> &[Value] {
    v.as_array().map_or(&[], Vec::as_slice)
}

/// Texto de várias linhas, sem os `\r` do Windows.
fn bloco(v: &Value) -> String {
    texto(v).replace('\r', "")
}

fn checklist(c: &Value) -> Checklist {
    Checklist {
        id: inteiro(&c["id"]).unwrap_or_default(),
        nome: texto(&c["nome"]),
        descricao: bloco(&c["descricao"]),
        criticidades: lista_de(&c["criticidades"]).iter().filter_map(inteiro).collect(),
        itens: lista_de(&c["itens"])
            .iter()
            .map(|i| ItemChecklist {
                id: inteiro(&i["id"]).unwrap_or_default(),
                descricao: texto(&i["descricao"]),
                opcoes: lista_de(&i["opcoes"]).iter().map(texto).filter(|o| !o.is_empty()).collect(),
            })
            .collect(),
        versao: inteiro(&c["versao"]).unwrap_or_default(),
        atualizado_em: texto(&c["atualizado_em"]),
        atualizado_por: texto(&c["atualizado_por"]),
        encontrada: true,
    }
}

fn fiqi(f: &Value, produtos: &HashMap<i64, &Value>) -> Fiqi {
    let ferramentas = lista_de(&f["ferramentas"])
        .iter()
        .filter_map(inteiro)
        .map(|cod| match produtos.get(&cod) {
            Some(p) => {
                let (codigo, descricao) = (texto(&p["codigoProprio"]), texto(&p["descricao"]));
                if codigo.is_empty() { descricao } else { format!("{codigo} · {descricao}") }
            }
            None => format!("Produto {cod} (fora do cadastro)"),
        })
        .collect();
    Fiqi {
        id: inteiro(&f["id"]).unwrap_or_default(),
        nome: texto(&f["nome"]),
        operacao: bloco(&f["operacao"]),
        ferramentas,
        inspecao: bloco(&f["inspecao"]),
        observacoes: bloco(&f["observacoes"]),
        anexos: lista_de(&f["anexos"])
            .iter()
            .filter_map(|a| {
                Some(Anexo {
                    id: inteiro(&a["id"])?,
                    nome: texto(&a["nome"]),
                    tipo: texto(&a["tipo"]),
                    descricao: texto(&a["descricao"]),
                })
            })
            .collect(),
        versao: inteiro(&f["versao"]).unwrap_or_default(),
        atualizado_em: texto(&f["atualizado_em"]),
        atualizado_por: texto(&f["atualizado_por"]),
        encontrada: true,
    }
}

/// Bytes de um anexo da FIQI, em outra thread.
pub async fn anexo_async(raiz: String, id: i64) -> Result<Vec<u8>, String> {
    let (tx, rx) = futures::channel::oneshot::channel();
    std::thread::spawn(move || {
        let r = crate::conexao::get_bytes(&raiz, &format!("/api/panorama/fiqi/anexos/{id}"));
        let _ = tx.send(r.map_err(|e| format!("{e:#}")));
    });
    rx.await.unwrap_or_else(|_| Err("a busca foi interrompida".into()))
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
/// `cadastros`: `None` = sem os Dados P/ OP.
pub fn montar(
    lista: &Value,
    ops: &[Value],
    produtos: &[Value],
    parciais: &[Value],
    cadastros: Option<&Cadastros>,
    maquina: &str,
) -> Painel {
    let produtos: HashMap<i64, &Value> = produtos.iter().filter_map(|p| Some((inteiro(&p["codigo"])?, p))).collect();
    let ops_por_codigo: HashMap<i64, &Value> = ops.iter().filter_map(|o| Some((inteiro(&o["codigo"])?, o))).collect();
    let parciais = parciais_de(parciais);
    let consumido = consumo_parcial_global(ops, &parciais);

    let mut painel = Painel::default();
    let cartoes = cartoes_da_maquina(lista, maquina);
    painel.cartoes = cartoes.iter().map(|c| c.to_string()).collect();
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
                    let cod_produto = inteiro(&item["codProduto"]);
                    let cad = cod_produto.and_then(|c| produtos.get(&c));
                    let dados_op = match (cadastros, cod_produto) {
                        (Some(c), Some(cod)) => c.do_produto(cod, &produtos),
                        (Some(_), None) => SituacaoDadosOp::SemCadastro,
                        (None, _) => SituacaoDadosOp::SemBusca,
                    };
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
                        cod_produto,
                        codigo_proprio: texto(&item["codigoProprio"]),
                        descricao: texto(&item["descricao"]),
                        peso_un: cad.map_or(0.0, |p| num(&p["pesoLiquido"])),
                        quant,
                        feito,
                        insumos,
                        dados_op,
                        volumes: Vec::new(),
                        retirados: HashSet::new(),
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

// ========================================================= volumes ===

/// Um volume lançado no realizado parcial (hoje pelo Panorama de Injetados).
#[derive(Debug, Clone, PartialEq)]
pub struct Volume {
    /// Peças no volume.
    pub quant: f64,
    /// Quem lançou.
    pub operador: String,
    /// "14/12/2026 09:36" (hora local).
    pub em: String,
}

/// Se o volume `n` (1 = primeiro) de `total` previstos passa pela Qualidade.
/// Primeiro e último sempre; além deles, pela criticidade do produto:
/// 1 = todos; 2 = 1 sim, 1 não; 3 = 1 sim, 2 não; 4 = 1 sim, 3 não;
/// 5 = também o do meio. Outra (ou sem cadastro): só primeiro e último.
pub fn inspecionar(n: usize, total: usize, criticidade: Option<i64>) -> bool {
    if n == 1 || n == total {
        return true;
    }
    match criticidade {
        Some(c @ 1..=4) => (n - 1).is_multiple_of(c as usize),
        Some(5) => n == total.div_ceil(2),
        _ => false,
    }
}

/// Busca os lançamentos de cada OP e põe os volumes em cada linha. Sem eles a
/// produção continua na tela, com um aviso.
fn buscar_volumes(raiz: &str, painel: &mut Painel) {
    for op in &mut painel.ops {
        let caminho = format!("/api/panorama/parciais/lancamentos?op={}", op.codigo);
        let lancamentos = match crate::conexao::get_json(raiz, &caminho) {
            Ok(Value::Array(v)) => v,
            Ok(_) => {
                painel.avisos.push(format!("OP {}: o servidor não devolveu a lista de lançamentos.", op.codigo));
                continue;
            }
            Err(e) => {
                painel.avisos.push(format!("OP {}: não consegui buscar os lançamentos dos volumes: {e:#}", op.codigo));
                continue;
            }
        };
        let mut por_linha = volumes_de(&lancamentos);
        for (i, l) in op.itens.iter_mut().enumerate() {
            if let Some(cod) = l.cod_produto {
                l.volumes = por_linha.remove(&(i, cod)).unwrap_or_default();
            }
        }
    }
}

/// Cada lançamento guarda o total da linha naquele momento (ex.: 10 volumes de
/// 100, depois 31 de 100). Os volumes que aparecem num lançamento são de quem o
/// fez, na hora dele; se o total diminui (correção), saem os volumes mais novos.
/// Volumes por (posição da linha, produto), do mais antigo ao mais novo.
fn volumes_de(lancamentos: &[Value]) -> HashMap<(usize, i64), Vec<Volume>> {
    // Quantidade por volume como chave (milésimos, para comparar sem erro de f64).
    let chave = |q: f64| (q * 1000.0).round() as i64;
    let mut out: HashMap<(usize, i64), Vec<Volume>> = HashMap::new();
    for l in lancamentos {
        let (Some(linha), Some(cod)) = (inteiro(&l["linha"]).and_then(|i| usize::try_from(i).ok()), inteiro(&l["cod_produto"]))
        else {
            continue;
        };
        let atuais = out.entry((linha, cod)).or_default();
        let operador = [&l["usuario"], &l["maquina"]].into_iter().map(texto).find(|s| !s.is_empty());
        let novo = |quant| Volume {
            quant,
            operador: operador.clone().unwrap_or_else(|| "—".into()),
            em: data_hora(&texto(&l["em"])),
        };
        let realizado = num(&l["realizado"]);

        // O que a linha tem depois do lançamento: (peças por volume, quantos volumes).
        let mut alvo: Vec<(f64, usize)> = l["grupos"]
            .as_array()
            .map(|g| g.iter().map(|g| (num(&g["qtd_volume"]), num(&g["volumes"]).round().max(0.0) as usize)).collect())
            .unwrap_or_default();
        if alvo.is_empty() && num(&l["qtd_volume"]) > 0.0 {
            alvo.push((num(&l["qtd_volume"]), num(&l["volumes"]).round().max(0.0) as usize));
        }
        alvo.retain(|&(q, n)| q > 0.0 && n > 0);
        if alvo.is_empty() {
            // Sem volumes informados: a diferença do total vira um volume só.
            let soma: f64 = atuais.iter().map(|v| v.quant).sum();
            if realizado <= 0.0 || realizado < soma {
                atuais.clear();
            }
            let soma: f64 = atuais.iter().map(|v| v.quant).sum();
            if realizado > soma {
                atuais.push(novo(realizado - soma));
            }
            continue;
        }
        // Tira os volumes a mais (os mais novos primeiro) de cada quantidade.
        let quer = |q: f64| alvo.iter().filter(|a| chave(a.0) == chave(q)).map(|a| a.1).sum::<usize>();
        let mut i = atuais.len();
        while i > 0 {
            i -= 1;
            let q = atuais[i].quant;
            if atuais.iter().filter(|v| chave(v.quant) == chave(q)).count() > quer(q) {
                atuais.remove(i);
            }
        }
        // E põe os que faltam, deste lançamento.
        for &(q, n) in &alvo {
            let tem = atuais.iter().filter(|v| chave(v.quant) == chave(q)).count();
            for _ in tem..n {
                atuais.push(novo(q));
            }
        }
    }
    out
}

/// "2026-12-14T12:36:11.8Z" → "14/12/2026 09:36" (hora local); se não entender, como veio.
fn data_hora(s: &str) -> String {
    chrono::DateTime::parse_from_rfc3339(s)
        .map(|d| d.with_timezone(&chrono::Local).format("%d/%m/%Y %H:%M").to_string())
        .unwrap_or_else(|_| s.to_string())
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
        let p = montar(&lista(), &ops, &produtos, &parciais, None, "MAQUINA 2");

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
        // 200 feitas × 0,01 h/pç.
        assert!((l.horas_feitas() - 2.0).abs() < 1e-9);
        assert!(p.tem_mo() && p.linhas_sem_mo() == 0);
        assert_eq!(l.dados_op, SituacaoDadosOp::SemBusca);
    }

    #[test]
    fn dados_op_casam_pelo_produto_da_linha() {
        let ops = [json!({"codigo": 1390, "produtos": [{"codProduto": "1", "quant": 10}, {"codProduto": 3, "quant": 5}]})];
        let produtos = [json!({"codigo": 99, "codigoProprio": "500", "descricao": "CAIXA"})];
        let cadastros = Cadastros {
            dados_op: vec![
                json!({"produtos": [7], "criticidade": 1, "tipo_volume": 99, "qtd_volume": 1.0}),
                json!({"produtos": [1, 2], "criticidade": 4, "checklist_criticidade": 2, "checklist_setup": null, "fiqi": 8,
                    "tipo_volume": 99, "qtd_volume": 600.0, "atencoes": "a\r\nb"}),
            ],
            checklists: vec![json!({"id": 2, "nome": "Padrão", "criticidades": [1, 4],
                "itens": [{"id": 1, "descricao": "Rebarba?", "opcoes": ["Sim", "Não", ""]}]})],
            fiqi: vec![json!({"id": 5, "nome": "Tampa", "ferramentas": [99, 42], "operacao": "x\r\ny",
                "anexos": [{"id": 3, "nome": "a.jpg", "tipo": "image/jpeg", "tamanho": 10}]})],
        };
        let p = montar(&lista(), &ops, &produtos, &[], Some(&cadastros), "MAQUINA 2");
        let esperado = DadosOp {
            criticidade: 4,
            checklist_criticidade: Some(Checklist {
                id: 2,
                nome: "Padrão".into(),
                criticidades: vec![1, 4],
                itens: vec![ItemChecklist { id: 1, descricao: "Rebarba?".into(), opcoes: vec!["Sim".into(), "Não".into()] }],
                encontrada: true,
                ..Checklist::default()
            }),
            checklist_setup: None,
            fiqi: Some(Fiqi { id: 8, nome: "nº 8".into(), ..Fiqi::default() }),
            tipo_volume: "500 · CAIXA".into(),
            qtd_volume: 600.0,
            atencoes: "a\nb".into(),
        };
        assert_eq!(p.ops[0].itens[0].dados_op, SituacaoDadosOp::Cadastrado(Box::new(esperado)));
        assert_eq!(p.ops[0].itens[1].dados_op, SituacaoDadosOp::SemCadastro);

        let f = fiqi(&cadastros.fiqi[0], &HashMap::from([(99, &produtos[0])]));
        assert_eq!(f.ferramentas, ["500 · CAIXA", "Produto 42 (fora do cadastro)"]);
        assert_eq!(f.operacao, "x\ny");
        assert!(f.encontrada && f.anexos.len() == 1 && f.anexos[0].eh_imagem());
    }

    /// Com o servidor no ar: `cargo test -- --ignored --nocapture`.
    #[test]
    #[ignore = "precisa do servidor"]
    fn busca_no_servidor_de_verdade() {
        dotenvy::dotenv().ok();
        let raiz = crate::config::url_servidor();
        for m in carregar(&raiz, None, true).unwrap().maquinas {
            let p = carregar(&raiz, Some(&m), true).unwrap().painel.unwrap();
            println!("{m}: avisos {:?}", p.avisos);
            for (op, l) in p.ops.iter().flat_map(|o| o.itens.iter().map(move |l| (o.codigo, l))) {
                println!("  OP {op} {}: feito {} volumes {} ({:?})", l.descricao, l.feito, l.volumes.len(), l.volumes.last());
            }
        }
    }

    #[test]
    fn maquina_sem_cartoes_avisa() {
        let p = montar(&lista(), &[], &[], &[], None, "MAQUINA 10");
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

    #[test]
    fn volumes_saem_das_diferencas_entre_lancamentos() {
        let l = |linha: i64, volumes: f64, qtd: f64, quem: &str, em: &str| {
            json!({"op": 1382, "linha": linha, "cod_produto": 80, "em": em, "usuario": quem,
                "realizado": volumes * qtd, "grupos": [{"volumes": volumes, "qtd_volume": qtd}]})
        };
        let lancamentos = [
            l(0, 2.0, 100.0, "Paulo Lima", "2026-12-08T11:59:35Z"),
            l(0, 4.0, 100.0, "Joao Rodrigues", "2026-12-09T11:24:25Z"),
            // Correção: eram 3, não 4 (sai o mais novo).
            l(0, 3.0, 100.0, "Joao Rodrigues", "2026-12-09T11:30:00Z"),
            l(1, 1.0, 50.0, "Paulo Lima", "2026-12-10T10:00:00Z"),
            // Lançamento apagado: realizado 0, sem grupos.
            json!({"op": 1382, "linha": 1, "cod_produto": 80, "em": "x", "realizado": 0, "grupos": null}),
        ];
        let v = volumes_de(&lancamentos);
        let linha0 = &v[&(0, 80)];
        let quem: Vec<&str> = linha0.iter().map(|v| v.operador.as_str()).collect();
        assert_eq!(quem, ["Paulo Lima", "Paulo Lima", "Joao Rodrigues"]);
        assert!(linha0.iter().all(|v| v.quant == 100.0));
        assert!(linha0[0].em.starts_with("08/12/2026"), "{}", linha0[0].em);
        assert!(v[&(1, 80)].is_empty());
    }

    #[test]
    fn volumes_para_a_qualidade() {
        let marcados = |total, c| (1..=total).filter(|&n| inspecionar(n, total, c)).collect::<Vec<_>>();
        assert_eq!(marcados(5, Some(1)), [1, 2, 3, 4, 5]);
        assert_eq!(marcados(8, Some(2)), [1, 3, 5, 7, 8]);
        assert_eq!(marcados(10, Some(3)), [1, 4, 7, 10]);
        assert_eq!(marcados(10, Some(4)), [1, 5, 9, 10]);
        assert_eq!(marcados(9, Some(5)), [1, 5, 9]);
        assert_eq!(marcados(10, Some(5)), [1, 5, 10]);
        assert_eq!(marcados(10, Some(6)), [1, 10]);
        assert_eq!(marcados(10, None), [1, 10]);
    }
}
