//! Permissões dos botões (aba Configurações > Gerir permissões): cada botão pode
//! exigir um ou mais cargos do RH. As regras ficam no servidor
//! (`/api/terminal-op/permissoes`) e valem em todos os terminais.
//!
//! Os cargos e quem os tem vêm das informações adicionais do RH
//! (`/api/rh/info-adicional`: `roles` e `employee_roles`, por CPF). Botão sem
//! regra é livre; com regra, pede a tag RFID de alguém com um dos cargos.

use std::collections::{BTreeMap, HashMap};

use anyhow::Result;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::operador::Operador;

/// Botões que podem exigir cargo.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Botao {
    DadosOp,
    ChecklistSetup,
    FiqiOp,
    VerificarQualidade,
    FecharPalet,
    Retiradas,
    AlterarRetirada,
    Checklist,
    Anexo,
    AtualizarProducao,
    Insumos,
    GradeVolumes,
    HistoricoOperadores,
    Tema,
    Injetora,
}

impl Botao {
    pub const TODOS: [Botao; 15] = [
        Botao::DadosOp,
        Botao::ChecklistSetup,
        Botao::FiqiOp,
        Botao::VerificarQualidade,
        Botao::FecharPalet,
        Botao::Retiradas,
        Botao::AlterarRetirada,
        Botao::Checklist,
        Botao::Anexo,
        Botao::AtualizarProducao,
        Botao::Insumos,
        Botao::GradeVolumes,
        Botao::HistoricoOperadores,
        Botao::Tema,
        Botao::Injetora,
    ];

    /// Chave gravada no servidor (não mudar: as regras gravadas usam ela).
    pub fn id(self) -> &'static str {
        match self {
            Botao::DadosOp => "dados_op",
            Botao::ChecklistSetup => "checklist_setup",
            Botao::FiqiOp => "fiqi_op",
            Botao::VerificarQualidade => "verificar_qualidade",
            Botao::FecharPalet => "fechar_palet",
            Botao::Retiradas => "mostrar_retiradas",
            Botao::AlterarRetirada => "alterar_retirada",
            Botao::Checklist => "checklist",
            Botao::Anexo => "anexo_fiqi",
            Botao::AtualizarProducao => "atualizar_producao",
            Botao::Insumos => "insumos",
            Botao::GradeVolumes => "grade_volumes",
            Botao::HistoricoOperadores => "historico_operadores",
            Botao::Tema => "tema",
            Botao::Injetora => "injetora",
        }
    }

    pub fn nome(self) -> &'static str {
        match self {
            Botao::DadosOp => "Dados Op (visão geral e FIQI)",
            Botao::ChecklistSetup => "CHECKLIST SETUP da OP (preencher ou ver)",
            Botao::FiqiOp => "FIQI da OP (conferir e assinar ou ver)",
            Botao::VerificarQualidade => "Verificação de qualidade do volume (preencher ou ver)",
            Botao::FecharPalet => "Fechar palet (menu do volume)",
            Botao::Retiradas => "Mostrar retiradas (palets fechados)",
            Botao::AlterarRetirada => "Alterar ou apagar palet fechado",
            Botao::Checklist => "Abrir checklist",
            Botao::Anexo => "Abrir foto ou arquivo da FIQI",
            Botao::AtualizarProducao => "Atualizar produção",
            Botao::Insumos => "Mostrar/esconder insumos",
            Botao::GradeVolumes => "Linhas e colunas dos volumes lançados",
            Botao::HistoricoOperadores => "Histórico de operadores",
            Botao::Tema => "Trocar tema (claro/escuro)",
            Botao::Injetora => "Trocar injetora (Pesagem)",
        }
    }
}

/// Regra que não é de botão: cargos que podem assinar a Checklist Setup (o
/// servidor confere a assinatura com ela). Sem cargo, ninguém assina.
pub const ASSINAR_SETUP: &str = "assinar_checklist_setup";
/// Cargos que podem assinar a FIQI da OP (sem cargo, ninguém assina).
pub const ASSINAR_FIQI: &str = "assinar_fiqi";
/// Cargos que podem assinar a verificação de qualidade de um volume (sem cargo, ninguém assina).
pub const ASSINAR_QUALIDADE: &str = "assinar_verificacao_qualidade";

/// Regras como ficam no servidor.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Permissoes {
    /// Id do botão → ids dos cargos que podem usá-lo.
    pub regras: BTreeMap<String, Vec<String>>,
}

/// Como está no servidor. `versao` 0 = nada gravado ainda.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Documento {
    pub dados: Permissoes,
    pub versao: i64,
}

impl Permissoes {
    /// Cargos que podem usar o botão (`None` = livre).
    pub fn exigidos(&self, b: Botao) -> Option<&[String]> {
        self.regras.get(b.id()).map(Vec::as_slice).filter(|c| !c.is_empty())
    }

    /// Marca ou desmarca um cargo na regra do botão (sem cargo = livre).
    pub fn alternar(&mut self, b: Botao, cargo: &str) {
        self.alternar_regra(b.id(), cargo);
    }

    /// Cargos da `regra` de assinatura (`ASSINAR_SETUP`, `ASSINAR_FIQI`); vazio = ninguém assina.
    pub fn assinantes(&self, regra: &str) -> &[String] {
        self.regras.get(regra).map_or(&[], Vec::as_slice)
    }

    pub fn alternar_assinante(&mut self, regra: &str, cargo: &str) {
        self.alternar_regra(regra, cargo);
    }

    fn alternar_regra(&mut self, chave: &str, cargo: &str) {
        let lista = self.regras.entry(chave.to_string()).or_default();
        if let Some(i) = lista.iter().position(|c| c == cargo) {
            lista.remove(i);
        } else {
            lista.push(cargo.to_string());
            lista.sort();
        }
        if lista.is_empty() {
            self.regras.remove(chave);
        }
    }
}

/// Só os dígitos ("123.456.789-00" → "12345678900").
pub fn so_digitos(cpf: &str) -> String {
    cpf.chars().filter(char::is_ascii_digit).collect()
}

/// Cargo cadastrado no RH.
#[derive(Debug, Clone, PartialEq)]
pub struct Cargo {
    pub id: String,
    pub nome: String,
}

/// Cargos do RH e quem tem cada um.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Cargos {
    pub lista: Vec<Cargo>,
    /// CPF (só dígitos) → ids dos cargos.
    pub de_cpf: HashMap<String, Vec<String>>,
}

impl Cargos {
    pub fn nome(&self, id: &str) -> String {
        self.lista.iter().find(|c| c.id == id).map_or_else(|| format!("{id} (cargo não existe mais no RH)"), |c| c.nome.clone())
    }

    pub fn da_pessoa(&self, cpf: &str) -> &[String] {
        self.de_cpf.get(&so_digitos(cpf)).map_or(&[], Vec::as_slice)
    }

    /// CPFs (só dígitos) de quem tem o cargo.
    pub fn quem_tem<'a>(&'a self, cargo: &'a str) -> impl Iterator<Item = &'a String> + 'a {
        self.de_cpf.iter().filter(move |(_, c)| c.iter().any(|x| x == cargo)).map(|(cpf, _)| cpf)
    }
}

fn cargos_de(info: &Value) -> Cargos {
    let d = &info["dados"];
    let lista = d["roles"]
        .as_array()
        .map(|l| {
            l.iter()
                .filter_map(|r| {
                    let id = r["id"].as_str()?.trim().to_string();
                    let nome = r["name"].as_str().map(str::trim).filter(|n| !n.is_empty()).unwrap_or(&id).to_string();
                    (!id.is_empty()).then_some(Cargo { id, nome })
                })
                .collect()
        })
        .unwrap_or_default();
    let de_cpf = d["employee_roles"]
        .as_object()
        .map(|m| {
            m.iter()
                .map(|(cpf, c)| {
                    let ids = c.as_array().map(|l| l.iter().filter_map(|x| x.as_str().map(String::from)).collect());
                    (so_digitos(cpf), ids.unwrap_or_default())
                })
                .collect()
        })
        .unwrap_or_default();
    Cargos { lista, de_cpf }
}

/// Funcionário da lista do RH (para mostrar o nome de quem tem cada cargo).
#[derive(Debug, Clone, PartialEq)]
pub struct Funcionario {
    pub cpf: String,
    pub nome: String,
}

fn funcionarios(lista: &Value) -> Vec<Funcionario> {
    lista
        .as_array()
        .map(|l| {
            l.iter()
                .filter(|f| !f["teste"].as_bool().unwrap_or(false))
                .filter_map(|f| {
                    let cpf = so_digitos(f["cpf"].as_str()?);
                    let nome = f["nome"].as_str()?.trim().to_string();
                    (!cpf.is_empty() && !nome.is_empty()).then_some(Funcionario { cpf, nome })
                })
                .collect()
        })
        .unwrap_or_default()
}

// ========================================================= servidor ===

const CAMINHO: &str = "/api/terminal-op/permissoes";

fn em_thread<T: Send + 'static>(f: impl FnOnce() -> Result<T> + Send + 'static) -> impl Future<Output = Result<T, String>> {
    let (tx, rx) = futures::channel::oneshot::channel();
    std::thread::spawn(move || {
        let _ = tx.send(f().map_err(|e| format!("{e:#}")));
    });
    async move { rx.await.unwrap_or_else(|_| Err("interrompido".into())) }
}

pub async fn carregar_async(raiz: String) -> Result<Documento, String> {
    em_thread(move || Ok(serde_json::from_value(crate::conexao::get_json(&raiz, CAMINHO)?)?)).await
}

/// Grava (exige a senha das configurações). `versao` = a que foi lida.
pub async fn gravar_async(raiz: String, senha: String, versao: i64, dados: Permissoes) -> Result<Documento, String> {
    em_thread(move || {
        let corpo = json!({ "senha": senha, "versao": versao, "dados": dados });
        Ok(serde_json::from_value(crate::conexao::put_json(&raiz, CAMINHO, &corpo)?)?)
    })
    .await
}

/// Cargos do RH e os nomes de quem os tem (para a aba Gerir permissões).
pub async fn cargos_async(raiz: String) -> Result<(Cargos, Vec<Funcionario>), String> {
    em_thread(move || {
        let cargos = cargos_de(&crate::conexao::get_json(&raiz, "/api/rh/info-adicional")?);
        let pessoas = funcionarios(&crate::conexao::get_json(&raiz, "/api/rh/funcionarios")?);
        Ok((cargos, pessoas))
    })
    .await
}

/// Dono da tag e os cargos dele, lidos agora no RH. `None` = tag sem dono.
pub async fn quem_e_async(raiz: String, tag: String) -> Result<Option<(Operador, Cargos)>, String> {
    em_thread(move || {
        let Some(o) = crate::operador::buscar(&raiz, &tag)? else { return Ok(None) };
        let cargos = cargos_de(&crate::conexao::get_json(&raiz, "/api/rh/info-adicional")?);
        Ok(Some((o, cargos)))
    })
    .await
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn regra_por_cargo() {
        let mut p = Permissoes::default();
        assert!(p.exigidos(Botao::DadosOp).is_none(), "sem regra = livre");
        p.alternar(Botao::DadosOp, "ppcp");
        p.alternar(Botao::DadosOp, "encarregado-injecao");
        assert_eq!(p.exigidos(Botao::DadosOp).unwrap(), ["encarregado-injecao", "ppcp"]);
        p.alternar(Botao::DadosOp, "ppcp");
        p.alternar(Botao::DadosOp, "encarregado-injecao");
        assert!(p.exigidos(Botao::DadosOp).is_none() && p.regras.is_empty(), "desmarcou tudo = livre");
    }

    #[test]
    fn le_cargos_do_rh() {
        let info = json!({"versao": 3, "dados": {
            "roles": [{"id": "ppcp", "name": "PPCP", "description": ""}, {"id": "insp", "name": ""}],
            "employee_roles": {"12345678900": ["ppcp", "insp"], "98765432100": ["insp"]}
        }});
        let c = cargos_de(&info);
        assert_eq!(c.lista.iter().map(|x| x.nome.as_str()).collect::<Vec<_>>(), ["PPCP", "insp"]);
        assert_eq!(c.da_pessoa("123.456.789-00"), ["ppcp", "insp"]);
        assert!(c.da_pessoa("111").is_empty());
        let mut quem: Vec<_> = c.quem_tem("insp").collect();
        quem.sort();
        assert_eq!(quem, ["12345678900", "98765432100"]);
    }

    #[test]
    fn botoes_com_ids_diferentes() {
        let ids: std::collections::HashSet<_> = Botao::TODOS.iter().map(|b| b.id()).collect();
        assert_eq!(ids.len(), Botao::TODOS.len());
        assert!([ASSINAR_SETUP, ASSINAR_FIQI, ASSINAR_QUALIDADE].iter().all(|r| !ids.contains(r)), "as regras de assinar não são botões");
    }

    #[test]
    fn cargos_que_assinam() {
        let mut p = Permissoes::default();
        assert!(p.assinantes(ASSINAR_SETUP).is_empty(), "sem cargo, ninguém assina");
        p.alternar_assinante(ASSINAR_SETUP, "inspetor-de-qualidade");
        assert_eq!(p.assinantes(ASSINAR_SETUP), ["inspetor-de-qualidade"]);
        assert!(Botao::TODOS.iter().all(|&b| p.exigidos(b).is_none()), "não trava botão nenhum");
        p.alternar_assinante(ASSINAR_SETUP, "inspetor-de-qualidade");
        assert!(p.regras.is_empty());
    }

    /// Lê os cargos do servidor de verdade (`cargo test -- --ignored`).
    #[test]
    #[ignore]
    fn cargos_no_servidor_de_verdade() {
        dotenvy::dotenv().ok();
        let raiz = crate::config::url_servidor();
        let c = cargos_de(&crate::conexao::get_json(&raiz, "/api/rh/info-adicional").unwrap());
        let pessoas = funcionarios(&crate::conexao::get_json(&raiz, "/api/rh/funcionarios").unwrap());
        for cargo in &c.lista {
            let com_nome = c.quem_tem(&cargo.id).filter(|cpf| pessoas.iter().any(|f| &f.cpf == *cpf)).count();
            println!("{}: {} pessoa(s), {} com nome no RH", cargo.nome, c.quem_tem(&cargo.id).count(), com_nome);
        }
    }
}
