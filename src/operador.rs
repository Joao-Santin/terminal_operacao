//! Quem é o operador de uma tag RFID: `GET /api/rh/funcionarios?tag=` do
//! servidor, que cruza `employee_tags` (`{"cpf": "tag"}`) das informações
//! adicionais do RH (`rh_info_adicional`) com os cadastros do AFD atual.

use anyhow::Result;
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

fn buscar(raiz: &str, tag: &str) -> Result<Option<Operador>> {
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
}
