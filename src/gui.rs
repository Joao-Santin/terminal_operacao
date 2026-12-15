//! Interface gráfica (iced, tema Gruvbox): tela inicial e aba Configurações
//! protegida por senha (conferida no servidor: `SENHA_CONFIG_TERMINAL_OP` de lá).

use std::{
    collections::{HashMap, HashSet, VecDeque},
    sync::OnceLock,
};

use iced::{
    Alignment::Center,
    Background, Border, ContentFit, Element, Font,
    Length::{Fill, FillPortion},
    Subscription, Task, Theme, font,
    alignment::{Horizontal, Vertical},
    widget::{
        Column, Stack, button, center, column, container, image, mouse_area, opaque, operation, pick_list, row, scrollable,
        space, table, text, text_input,
    },
};

use crate::{
    balanca::{self, Ajuste, Evento, Montador, Pedido, Peso},
    conexao::{self, Estado},
    config::{self, TipoTerminal},
    operador::{self, Operador},
    producao::{self, Anexo, Checklist, Dados, DadosOp, Fiqi, Insumo, Linha, Painel, SituacaoDadosOp, Volume},
    rfid,
};

/// Fonte do programa, escolhida ao iniciar (a de `config::fonte`).
static FONTE: OnceLock<Font> = OnceLock::new();
/// JetBrainsMono Nerd Font (`config::FONTE_PADRAO`), embutida para valer em qualquer computador.
const FONTE_PADRAO_REGULAR: &[u8] = include_bytes!("../assets/fonts/JetBrainsMonoNerdFont-Regular.ttf");
const FONTE_PADRAO_NEGRITO: &[u8] = include_bytes!("../assets/fonts/JetBrainsMonoNerdFont-Bold.ttf");

fn fonte() -> Font {
    *FONTE.get().unwrap_or(&Font::DEFAULT)
}

fn negrito() -> Font {
    Font { weight: font::Weight::Bold, ..fonte() }
}

/// `Font` de uma família pelo nome (o iced quer `&'static str`; são poucas, só ao escolher).
fn fonte_por_nome(nome: &str) -> Font {
    Font::with_name(Box::leak(nome.to_string().into_boxed_str()))
}

/// Famílias de fonte instaladas no computador, mais a embutida, em ordem alfabética.
fn fontes_instaladas() -> Vec<String> {
    let mut db = fontdb::Database::new();
    db.load_system_fonts();
    let mut nomes: Vec<String> =
        db.faces().filter_map(|f| f.families.first().map(|(n, _)| n.clone())).collect();
    nomes.push(config::FONTE_PADRAO.into());
    nomes.sort_by_key(|n| n.to_lowercase());
    nomes.dedup();
    nomes
}

/// Um `Relogio` a cada 20 s (atualiza o tempo do operador ativo).
fn relogio() -> futures::channel::mpsc::UnboundedReceiver<Message> {
    let (tx, rx) = futures::channel::mpsc::unbounded();
    std::thread::spawn(move || {
        while tx.unbounded_send(Message::Relogio).is_ok() {
            std::thread::sleep(std::time::Duration::from_secs(20));
        }
    });
    rx
}

/// Baixa o anexo para a pasta temporária e abre no programa padrão do Windows (PDF...).
async fn abrir_arquivo_async(raiz: String, a: Anexo) -> Result<(), String> {
    let (tx, rx) = futures::channel::oneshot::channel();
    std::thread::spawn(move || {
        let r = (|| -> anyhow::Result<()> {
            let bytes = conexao::get_bytes(&raiz, &format!("/api/panorama/fiqi/anexos/{}", a.id))?;
            let pasta = std::env::temp_dir().join("terminal_operacao");
            std::fs::create_dir_all(&pasta)?;
            let nome: String =
                a.nome.chars().map(|c| if c.is_alphanumeric() || " .-_".contains(c) { c } else { '_' }).collect();
            let caminho = pasta.join(format!("{}-{nome}", a.id));
            std::fs::write(&caminho, bytes)?;
            std::process::Command::new("explorer").arg(&caminho).spawn()?;
            Ok(())
        })();
        let _ = tx.send(r.map_err(|e| format!("{e:#}")));
    });
    rx.await.unwrap_or_else(|_| Err("interrompido".into()))
}

/// Confere a senha da aba Configurações no servidor, em outra thread.
async fn verificar_senha_async(raiz: String, senha: String) -> Result<bool, String> {
    let (tx, rx) = futures::channel::oneshot::channel();
    std::thread::spawn(move || {
        let _ = tx.send(conexao::verificar_senha(&raiz, &senha).map_err(|e| format!("{e:#}")));
    });
    rx.await.unwrap_or_else(|_| Err("interrompido".into()))
}

/// Painel de uma camada por cima da tela (fundo sólido, borda e sombra).
fn painel<'a>(conteudo: impl Into<Element<'a, Message>>) -> container::Container<'a, Message> {
    container(conteudo).padding(16).style(|t: &Theme| {
        let p = t.extended_palette();
        container::Style {
            background: Some(Background::Color(p.background.base.color)),
            border: Border { color: p.background.strong.color, width: 1.0, radius: 8.0.into() },
            shadow: iced::Shadow {
                color: iced::Color::from_rgba(0.0, 0.0, 0.0, 0.4),
                offset: iced::Vector::new(0.0, 4.0),
                blur_radius: 16.0,
            },
            ..container::Style::default()
        }
    })
}

/// Camada por cima da tela: escurece o fundo e mostra `painel`; clicar fora manda `fechar`.
fn camada<'a>(painel: container::Container<'a, Message>, posicao: Posicao, fechar: Message) -> Element<'a, Message> {
    let fundo = container(opaque(painel)).width(Fill).height(Fill).align_x(Horizontal::Center);
    let fundo = match posicao {
        Posicao::Topo => fundo.padding(iced::Padding { top: 64.0, ..iced::Padding::ZERO }),
        Posicao::Centro => fundo.align_y(Vertical::Center).padding(32),
        Posicao::Cheia => fundo.padding(24),
    };
    let fundo = fundo.style(|_| container::Style {
        background: Some(Background::Color(iced::Color::from_rgba(0.0, 0.0, 0.0, 0.35))),
        ..container::Style::default()
    });
    opaque(mouse_area(fundo).on_press(fechar))
}

/// Segundos Unix → "14:03" (com o dia, "27/11 14:03", se não for hoje).
fn hora(segundos: i64) -> String {
    use chrono::{Local, TimeZone};
    let Some(t) = Local.timestamp_opt(segundos, 0).single() else { return "?".into() };
    if t.date_naive() == Local::now().date_naive() { t.format("%H:%M").to_string() } else { t.format("%d/%m %H:%M").to_string() }
}

const ID_SENHA: &str = "senha_config";
/// Quadros recebidos mostrados no painel da balança.
const MAX_QUADROS: usize = 12;
/// Tags RFID mostradas (a atual e as anteriores).
const MAX_TAGS: usize = 6;
/// Últimos bytes crus mostrados no painel da balança.
const MAX_BYTES_CRUS: usize = 48;

type EstiloTexto = fn(&Theme) -> text::Style;
type EstiloBotao = fn(&Theme, button::Status) -> button::Style;

pub fn executar() -> iced::Result {
    let fonte = *FONTE.get_or_init(|| fonte_por_nome(&config::fonte()));
    iced::application(App::boot, App::update, App::view)
        .font(FONTE_PADRAO_REGULAR)
        .font(FONTE_PADRAO_NEGRITO)
        .default_font(fonte)
        .title("Terminal de Operação")
        .theme(App::tema)
        .subscription(App::subscription)
        .window_size((1280.0, 800.0))
        .run()
}

// ============================================================== estado ===

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Aba {
    Inicio,
    Configuracoes,
}

#[derive(Debug, Clone)]
enum Message {
    Aba(Aba),
    AlternarTema,
    Conexao(Estado),
    // Senha
    Senha(String),
    Desbloquear,
    /// Resposta do servidor à senha: `Ok(true)` confere, `Ok(false)` errada.
    SenhaConferida(Result<bool, String>),
    Bloquear,
    // Configurações
    CfgTipo(TipoTerminal),
    CfgUrl(String),
    CfgSalvarUrl,
    CfgUrlPadrao,
    CfgFonte(String),
    /// Abre o programa de novo (para aplicar a fonte) e fecha este.
    Reiniciar,
    // Balança
    Balanca(Evento),
    LimparLeituras,
    CfgBalPorta(String),
    CfgBalBaud(u32),
    CfgBalPedido(Pedido),
    CfgBalSalvar,
    AtualizarPortas,
    // Produção da injetora
    /// Escolhida na tela inicial (Pesagem).
    Injetora(String),
    /// Escolhida nas Configurações (Injeção).
    CfgInjetora(String),
    AtualizarProducao,
    Rfid(rfid::Evento),
    /// Dono da tag da leitura nº `u64`.
    Operador(u64, Result<Option<Operador>, String>),
    /// Abre/fecha o histórico de operadores.
    AlternarHistorico,
    FecharHistorico,
    /// Passou um tempo (atualiza o tempo do operador ativo).
    Relogio,
    /// Item da OP `i64` a mostrar (`None` = GERAL, todos).
    ItemOp(i64, Option<usize>),
    /// Mostra/esconde a tabela de insumos do item (OP, posição do item).
    AlternarInsumos(i64, usize),
    /// Tabela "Volumes lançados": linhas por coluna, colunas por janela.
    VolumesLinhas(usize),
    VolumesColunas(usize),
    /// Janela da tabela "Volumes lançados" do item (OP, posição do item, janela).
    JanelaVolumes(i64, usize, usize),
    // Dados P/ OP (só leitura)
    AbrirDadosOp,
    FecharDadosOp,
    AbrirChecklist(Checklist),
    FecharChecklist,
    AbrirImagem(Anexo),
    FecharImagem,
    /// Bytes do anexo `i64` da FIQI.
    Anexo(i64, Result<Vec<u8>, String>),
    /// Abre um anexo que não é imagem (PDF) no programa padrão do Windows.
    AbrirArquivo(Anexo),
    ArquivoAberto(Result<(), String>),
    /// Resultado da busca nº `u64` (as que chegam atrasadas são ignoradas).
    Producao(u64, Result<Dados, String>),
}

/// O que chegou da balança, para mostrar na tela.
#[derive(Default)]
struct Leituras {
    aberta: bool,
    erro: Option<String>,
    montador: Montador,
    peso: Option<Peso>,
    /// Últimos quadros, o mais novo primeiro.
    quadros: VecDeque<Vec<u8>>,
    bytes_crus: VecDeque<u8>,
    total_bytes: u64,
    total_quadros: u64,
}

struct App {
    aba: Aba,
    escuro: bool,
    /// Endereço em uso (muda a conexão quando muda).
    servidor: String,
    /// Tipo (área) do terminal em uso (vai no header da conexão).
    tipo: Option<TipoTerminal>,
    conectado: bool,
    erro_conexao: Option<String>,

    desbloqueado: bool,
    senha: String,
    erro_senha: Option<String>,
    /// Esperando o servidor conferir a senha.
    conferindo_senha: bool,

    cfg_url: String,
    /// Resultado do último "Salvar" (erro?, mensagem).
    status_tipo: Option<(bool, String)>,
    status_url: Option<(bool, String)>,

    /// Famílias de fonte que dá para escolher.
    fontes: Vec<String>,
    /// Fonte salva nas configurações (vale ao reiniciar).
    cfg_fonte: String,
    /// `cfg_fonte` pronta para a amostra na tela.
    amostra_fonte: Font,
    /// Fonte com que o programa abriu.
    fonte_em_uso: String,
    status_fonte: Option<(bool, String)>,

    /// Como a porta da balança está aberta agora (muda = reabre).
    balanca: Ajuste,
    leituras: Leituras,
    cfg_bal_porta: String,
    cfg_bal_baud: u32,
    cfg_bal_pedido: Pedido,
    portas: Vec<String>,
    status_balanca: Option<(bool, String)>,

    /// Injetora acompanhada (ver `Config::injetora`).
    injetora: Option<String>,
    /// Injetoras do quadro do Trello.
    maquinas: Vec<String>,
    painel: Option<Painel>,
    carregando: bool,
    erro_producao: Option<String>,
    /// Número da última busca pedida.
    pedido: u64,
    status_injetora: Option<(bool, String)>,

    /// Leitor RFID (só Injeção).
    rfid: LeiturasRfid,
    /// Quem ficou ativo e quando, o mais antigo primeiro (salvo em disco).
    turnos: Vec<operador::Turno>,
    erro_turnos: Option<String>,
    historico_aberto: bool,
    /// Agora, em segundos Unix (o `Relogio` atualiza).
    agora: i64,

    /// Item escolhido em cada OP (pela posição; sem entrada = GERAL).
    item_op: HashMap<i64, usize>,
    /// Itens (OP, posição) com a tabela de insumos aberta; padrão: escondida.
    insumos_abertos: HashSet<(i64, usize)>,
    /// Grade da tabela "Volumes lançados" (linhas, colunas).
    grade_volumes: (usize, usize),
    /// Janela mostrada da tabela "Volumes lançados" de cada item (OP, posição); padrão: a primeira.
    janela_volumes: HashMap<(i64, usize), usize>,
    /// Visão geral dos Dados P/ OP dos produtos em produção.
    dados_op_aberto: bool,
    checklist_aberta: Option<Checklist>,
    imagem_aberta: Option<Anexo>,
    /// Imagens dos anexos das FIQIs, pelo id (os arquivos não mudam).
    anexos: HashMap<i64, Arquivo>,
    status_arquivo: Option<(bool, String)>,
}

/// Imagem de um anexo da FIQI.
enum Arquivo {
    Buscando,
    Imagem(image::Handle),
    Erro(String),
}

/// Onde fica o painel de uma camada por cima da tela.
#[derive(Clone, Copy)]
enum Posicao {
    /// Logo abaixo da barra superior.
    Topo,
    Centro,
    /// Quase a tela toda.
    Cheia,
}

/// O que chegou do leitor RFID.
#[derive(Default)]
struct LeiturasRfid {
    /// `None` = ainda não se sabe.
    conectado: Option<bool>,
    erro: Option<String>,
    /// Últimas leituras, a mais nova primeiro.
    tags: VecDeque<LeituraTag>,
    total: u64,
}

/// Uma passagem de tag no leitor.
struct LeituraTag {
    /// Número da leitura (casa a resposta do servidor com ela).
    n: u64,
    tag: String,
    /// "27/11/2026 14:03:22".
    quando: String,
    /// Segundos Unix.
    em: i64,
    dono: Dono,
}

/// Quem é o dono da tag, segundo o servidor.
enum Dono {
    Buscando,
    Achado(Operador),
    NaoRegistrada,
    Erro(String),
}

impl App {
    /// A conexão abre sozinha pela `subscription`, logo ao iniciar.
    fn boot() -> (Self, Task<Message>) {
        let cfg = config::atual();
        let app = Self {
            aba: Aba::Inicio,
            escuro: true,
            servidor: config::url_servidor(),
            tipo: config::tipo(),
            conectado: false,
            erro_conexao: None,
            desbloqueado: false,
            senha: String::new(),
            erro_senha: None,
            conferindo_senha: false,
            cfg_url: cfg.servidor_url.unwrap_or_default(),
            status_tipo: None,
            status_url: None,
            fontes: fontes_instaladas(),
            cfg_fonte: config::fonte(),
            amostra_fonte: fonte(),
            fonte_em_uso: config::fonte(),
            status_fonte: None,
            balanca: config::ajuste_balanca(),
            leituras: Leituras::default(),
            cfg_bal_porta: cfg.balanca_porta.unwrap_or_default(),
            cfg_bal_baud: cfg.balanca_baud.unwrap_or(balanca::BAUD_PADRAO),
            cfg_bal_pedido: cfg.balanca_pedido,
            portas: balanca::portas(),
            status_balanca: None,
            injetora: cfg.injetora,
            maquinas: Vec::new(),
            painel: None,
            carregando: false,
            erro_producao: None,
            pedido: 0,
            status_injetora: None,
            rfid: LeiturasRfid::default(),
            turnos: operador::carregar_turnos(),
            erro_turnos: None,
            historico_aberto: false,
            agora: chrono::Local::now().timestamp(),
            item_op: HashMap::new(),
            insumos_abertos: HashSet::new(),
            grade_volumes: grade_volumes(),
            janela_volumes: HashMap::new(),
            dados_op_aberto: false,
            checklist_aberta: None,
            imagem_aberta: None,
            anexos: HashMap::new(),
            status_arquivo: None,
        };
        // A produção é buscada quando a conexão abre (aviso "conectado" do servidor).
        (app, Task::none())
    }

    fn subscription(&self) -> Subscription<Message> {
        let conexao = Subscription::run_with((self.servidor.clone(), self.tipo), conexao::fluxo).map(Message::Conexao);
        // Terminal de Injeção não tem balança (nem abre a porta); tem o leitor RFID.
        if !self.usa_balanca() {
            let rfid = Subscription::run_with(rfid::leitor(), rfid::fluxo).map(Message::Rfid);
            return Subscription::batch([conexao, rfid, Subscription::run(relogio)]);
        }
        Subscription::batch([conexao, Subscription::run_with(self.balanca.clone(), balanca::fluxo).map(Message::Balanca)])
    }

    fn usa_balanca(&self) -> bool {
        self.tipo != Some(TipoTerminal::Injecao)
    }

    fn tema(&self) -> Theme {
        if self.escuro { Theme::GruvboxDark } else { Theme::GruvboxLight }
    }

    fn update(&mut self, msg: Message) -> Task<Message> {
        match msg {
            Message::Aba(aba) => {
                self.aba = aba;
                match aba {
                    // Saiu das Configurações: tranca de novo.
                    Aba::Inicio => self.bloquear(),
                    Aba::Configuracoes if !self.desbloqueado => return operation::focus(ID_SENHA),
                    Aba::Configuracoes => {}
                }
            }
            Message::AlternarTema => self.escuro = !self.escuro,
            Message::Conexao(Estado::Conectado) => {
                self.conectado = true;
                self.erro_conexao = None;
            }
            Message::Conexao(Estado::Desconectado(e)) => {
                self.conectado = false;
                self.erro_conexao = Some(e);
            }
            Message::Conexao(Estado::Recarregar) | Message::AtualizarProducao => return self.carregar_producao(),
            Message::Injetora(m) => {
                if self.tipo == Some(TipoTerminal::Pesagem) {
                    return self.escolher_injetora(m);
                }
            }
            Message::CfgInjetora(m) => {
                if self.desbloqueado {
                    return self.escolher_injetora(m);
                }
            }
            Message::Producao(n, r) if n == self.pedido => {
                self.carregando = false;
                match r {
                    Ok(d) => {
                        self.maquinas = d.maquinas;
                        self.painel = d.painel;
                        self.erro_producao = None;
                        // A visão dos Dados P/ OP aberta acompanha a produção que chegou.
                        if self.dados_op_aberto {
                            return self.carregar_anexos();
                        }
                    }
                    // Mantém o que já estava na tela; só avisa.
                    Err(e) => self.erro_producao = Some(e),
                }
            }
            Message::Producao(..) => {}
            Message::Rfid(evento) => {
                let r = &mut self.rfid;
                match evento {
                    rfid::Evento::Leitor(c) => {
                        r.conectado = Some(c);
                        r.erro = None;
                    }
                    rfid::Evento::Erro(e) => r.erro = Some(e),
                    rfid::Evento::Tag(tag) => {
                        r.total += 1;
                        let n = r.total;
                        let agora = chrono::Local::now();
                        let quando = agora.format("%d/%m/%Y %H:%M:%S").to_string();
                        let em = agora.timestamp();
                        r.tags.push_front(LeituraTag { n, tag: tag.clone(), quando, em, dono: Dono::Buscando });
                        r.tags.truncate(MAX_TAGS);
                        return Task::perform(operador::buscar_async(self.servidor.clone(), tag), move |d| {
                            Message::Operador(n, d)
                        });
                    }
                }
            }
            Message::Operador(n, d) => {
                if let Some(l) = self.rfid.tags.iter_mut().find(|l| l.n == n) {
                    if let Ok(Some(o)) = &d
                        && operador::registrar(&mut self.turnos, o, l.em)
                    {
                        self.erro_turnos =
                            operador::salvar_turnos(&self.turnos).err().map(|e| format!("Histórico não salvo: {e:#}"));
                    }
                    l.dono = match d {
                        Ok(Some(o)) => Dono::Achado(o),
                        Ok(None) => Dono::NaoRegistrada,
                        Err(e) => Dono::Erro(e),
                    };
                }
            }
            Message::AlternarHistorico => self.historico_aberto = !self.historico_aberto,
            Message::FecharHistorico => self.historico_aberto = false,
            Message::Relogio => self.agora = chrono::Local::now().timestamp(),
            Message::ItemOp(op, Some(i)) => {
                self.item_op.insert(op, i);
            }
            Message::ItemOp(op, None) => {
                self.item_op.remove(&op);
            }
            Message::AlternarInsumos(op, i) => {
                if !self.insumos_abertos.remove(&(op, i)) {
                    self.insumos_abertos.insert((op, i));
                }
            }
            Message::VolumesLinhas(n) => self.salvar_grade_volumes((n, self.grade_volumes.1)),
            Message::VolumesColunas(n) => self.salvar_grade_volumes((self.grade_volumes.0, n)),
            Message::JanelaVolumes(op, i, janela) => {
                self.janela_volumes.insert((op, i), janela);
            }
            Message::AbrirDadosOp => {
                self.dados_op_aberto = true;
                self.status_arquivo = None;
                return self.carregar_anexos();
            }
            Message::FecharDadosOp => {
                self.dados_op_aberto = false;
                self.checklist_aberta = None;
                self.imagem_aberta = None;
            }
            Message::AbrirChecklist(c) => self.checklist_aberta = Some(c),
            Message::FecharChecklist => self.checklist_aberta = None,
            Message::AbrirImagem(a) => self.imagem_aberta = Some(a),
            Message::FecharImagem => self.imagem_aberta = None,
            Message::Anexo(id, r) => {
                let a = match r {
                    Ok(bytes) => Arquivo::Imagem(image::Handle::from_bytes(bytes)),
                    Err(e) => Arquivo::Erro(e),
                };
                self.anexos.insert(id, a);
            }
            Message::AbrirArquivo(a) => {
                self.status_arquivo = Some((false, format!("Abrindo {}...", a.nome)));
                return Task::perform(abrir_arquivo_async(self.servidor.clone(), a), Message::ArquivoAberto);
            }
            Message::ArquivoAberto(r) => {
                self.status_arquivo = r.err().map(|e| (true, format!("Não consegui abrir o arquivo: {e}")));
            }
            Message::Senha(s) => {
                self.senha = s;
                self.erro_senha = None;
            }
            // Quem confere é o servidor (SENHA_CONFIG_TERMINAL_OP de lá).
            Message::Desbloquear => {
                if self.conferindo_senha || self.senha.is_empty() {
                    return Task::none();
                }
                self.conferindo_senha = true;
                self.erro_senha = None;
                return Task::perform(
                    verificar_senha_async(self.servidor.clone(), self.senha.clone()),
                    Message::SenhaConferida,
                );
            }
            Message::SenhaConferida(r) => {
                self.conferindo_senha = false;
                self.senha.clear();
                match r {
                    Ok(true) => {
                        self.desbloqueado = true;
                        self.erro_senha = None;
                    }
                    Ok(false) => {
                        self.erro_senha = Some("Senha incorreta.".into());
                        return operation::focus(ID_SENHA);
                    }
                    Err(e) => {
                        self.erro_senha = Some(format!("Não consegui conferir a senha no servidor: {e}"));
                        return operation::focus(ID_SENHA);
                    }
                }
            }
            Message::Bloquear => {
                self.bloquear();
                return operation::focus(ID_SENHA);
            }
            Message::CfgTipo(t) => self.salvar_tipo(t),
            Message::CfgUrl(s) => {
                self.cfg_url = s;
                self.status_url = None;
            }
            Message::CfgSalvarUrl => self.salvar_url(),
            Message::CfgUrlPadrao => {
                self.cfg_url.clear();
                self.salvar_url();
            }
            Message::CfgFonte(f) => self.salvar_fonte(f),
            Message::Reiniciar => {
                let exe = std::env::current_exe().map_err(anyhow::Error::from);
                match exe.and_then(|e| std::process::Command::new(e).spawn().map_err(Into::into)) {
                    Ok(_) => return iced::exit(),
                    Err(e) => self.status_fonte = Some((true, format!("Não consegui reiniciar: {e:#}"))),
                }
            }
            Message::Balanca(evento) => self.balanca_evento(evento),
            Message::LimparLeituras => {
                let l = &mut self.leituras;
                l.quadros.clear();
                l.bytes_crus.clear();
                l.total_bytes = 0;
                l.total_quadros = 0;
                l.peso = None;
            }
            Message::CfgBalPorta(s) => {
                self.cfg_bal_porta = s;
                self.status_balanca = None;
            }
            Message::CfgBalBaud(b) => {
                self.cfg_bal_baud = b;
                self.status_balanca = None;
            }
            Message::CfgBalPedido(p) => {
                self.cfg_bal_pedido = p;
                self.status_balanca = None;
            }
            Message::CfgBalSalvar => self.salvar_balanca(),
            Message::AtualizarPortas => self.portas = balanca::portas(),
        }
        Task::none()
    }

    /// Busca no servidor as injetoras e o que está na escolhida (só Pesagem e Injeção).
    fn carregar_producao(&mut self) -> Task<Message> {
        if !self.tipo.is_some_and(TipoTerminal::usa_injetora) {
            return Task::none();
        }
        self.pedido += 1;
        self.carregando = true;
        let n = self.pedido;
        let com_dados_op = self.tipo == Some(TipoTerminal::Injecao);
        Task::perform(producao::carregar_async(self.servidor.clone(), self.injetora.clone(), com_dados_op), move |r| {
            Message::Producao(n, r)
        })
    }

    /// Busca as imagens das FIQIs em produção que ainda não estão na memória
    /// (as que deram erro são tentadas de novo).
    fn carregar_anexos(&mut self) -> Task<Message> {
        let Some(p) = &self.painel else { return Task::none() };
        let mut ids: Vec<i64> = p
            .ops
            .iter()
            .flat_map(|o| &o.itens)
            .filter_map(|l| match &l.dados_op {
                SituacaoDadosOp::Cadastrado(d) => d.fiqi.as_ref(),
                _ => None,
            })
            .flat_map(|f| &f.anexos)
            .filter(|a| a.eh_imagem() && !matches!(self.anexos.get(&a.id), Some(Arquivo::Buscando | Arquivo::Imagem(_))))
            .map(|a| a.id)
            .collect();
        ids.sort_unstable();
        ids.dedup();
        let tarefas = ids.into_iter().map(|id| {
            self.anexos.insert(id, Arquivo::Buscando);
            Task::perform(producao::anexo_async(self.servidor.clone(), id), move |r| Message::Anexo(id, r))
        });
        Task::batch(tarefas.collect::<Vec<_>>())
    }

    /// Grava a injetora escolhida e busca o que está nela.
    fn escolher_injetora(&mut self, maquina: String) -> Task<Message> {
        if self.injetora.as_ref() == Some(&maquina) {
            return Task::none();
        }
        let mut nova = config::atual();
        nova.injetora = Some(maquina.clone());
        if let Err(e) = config::salvar(nova) {
            self.status_injetora = Some((true, format!("Não salvei: {e:#}")));
            return Task::none();
        }
        self.status_injetora = Some((false, format!("Injetora definida: {maquina}.")));
        self.injetora = Some(maquina);
        self.painel = None;
        self.carregar_producao()
    }

    fn balanca_evento(&mut self, evento: Evento) {
        let l = &mut self.leituras;
        match evento {
            Evento::Aberta => {
                l.aberta = true;
                l.erro = None;
            }
            Evento::Erro(e) => {
                l.aberta = false;
                l.erro = Some(e);
            }
            Evento::Bytes(bytes) => {
                l.total_bytes += bytes.len() as u64;
                l.bytes_crus.extend(&bytes);
                while l.bytes_crus.len() > MAX_BYTES_CRUS {
                    l.bytes_crus.pop_front();
                }
                for quadro in l.montador.receber(&bytes) {
                    l.total_quadros += 1;
                    if let Some(p) = balanca::extrair_peso(&quadro) {
                        l.peso = Some(p);
                    }
                    l.quadros.push_front(quadro);
                    l.quadros.truncate(MAX_QUADROS);
                }
            }
        }
    }

    fn salvar_balanca(&mut self) {
        if !self.desbloqueado {
            return;
        }
        let mut nova = config::atual();
        nova.balanca_porta = Some(self.cfg_bal_porta.trim().to_uppercase()).filter(|p| !p.is_empty());
        nova.balanca_baud = Some(self.cfg_bal_baud);
        nova.balanca_pedido = self.cfg_bal_pedido;
        if let Err(e) = config::salvar(nova.clone()) {
            self.status_balanca = Some((true, format!("Não salvei: {e:#}")));
            return;
        }
        self.cfg_bal_porta = nova.balanca_porta.unwrap_or_default();
        let ajuste = config::ajuste_balanca();
        if ajuste != self.balanca {
            self.balanca = ajuste;
            self.leituras = Leituras::default();
        }
        self.status_balanca = Some((false, format!("Balança salva. Lendo {} a {} baud...", self.balanca.porta, self.balanca.baud)));
    }

    fn balanca_mudou(&self) -> bool {
        let c = config::atual();
        Some(self.cfg_bal_porta.trim().to_uppercase()).filter(|p| !p.is_empty()) != c.balanca_porta
            || Some(self.cfg_bal_baud) != c.balanca_baud
            || self.cfg_bal_pedido != c.balanca_pedido
    }

    fn bloquear(&mut self) {
        self.desbloqueado = false;
        self.senha.clear();
        self.erro_senha = None;
        self.status_tipo = None;
        self.status_url = None;
        self.status_balanca = None;
        self.status_injetora = None;
        self.status_fonte = None;
    }

    /// Escolher a fonte já grava; vale ao reiniciar o programa.
    fn salvar_fonte(&mut self, nome: String) {
        if !self.desbloqueado || self.cfg_fonte == nome {
            return;
        }
        let mut nova = config::atual();
        nova.fonte = (nome != config::FONTE_PADRAO).then(|| nome.clone());
        if let Err(e) = config::salvar(nova) {
            self.status_fonte = Some((true, format!("Não salvei: {e:#}")));
            return;
        }
        self.amostra_fonte = fonte_por_nome(&nome);
        self.status_fonte = Some(if nome == self.fonte_em_uso {
            (false, "Fonte salva (é a que já está em uso).".into())
        } else {
            (false, "Fonte salva. Reinicie o programa para aplicar.".into())
        });
        self.cfg_fonte = nome;
    }

    /// Muda a grade da tabela "Volumes lançados" e grava (vale para todos os itens).
    /// Com outra grade, as janelas mudam de tamanho: todas voltam para a primeira.
    fn salvar_grade_volumes(&mut self, grade: (usize, usize)) {
        self.grade_volumes = grade;
        self.janela_volumes.clear();
        let mut nova = config::atual();
        (nova.volumes_linhas, nova.volumes_colunas) = (Some(grade.0), Some(grade.1));
        if let Err(e) = config::salvar(nova) {
            eprintln!("Não salvei a grade dos volumes lançados: {e:#}");
        }
    }

    /// Escolher um tipo já grava (é um clique só, sem botão "Salvar").
    fn salvar_tipo(&mut self, tipo: TipoTerminal) {
        if !self.desbloqueado || self.tipo == Some(tipo) {
            return;
        }
        let mut nova = config::atual();
        nova.tipo = Some(tipo);
        if let Err(e) = config::salvar(nova) {
            self.status_tipo = Some((true, format!("Não salvei: {e:#}")));
            return;
        }
        self.tipo = config::tipo();
        self.status_tipo = Some((false, format!("Terminal definido como {tipo}.")));
        // A conexão reabre com o novo tipo e o aviso "conectado" busca de novo.
        self.painel = None;
        // A balança fecha na Injeção e reabre nos outros tipos (o RFID, o contrário):
        // começa a leitura do zero.
        self.leituras = Leituras::default();
        self.rfid = LeiturasRfid::default();
        self.erro_producao = None;
    }

    fn salvar_url(&mut self) {
        if !self.desbloqueado {
            return;
        }
        let url = match config::normalizar_url(&self.cfg_url) {
            Ok(u) => u,
            Err(e) => {
                self.status_url = Some((true, format!("Não salvei: {e}")));
                return;
            }
        };
        let mut nova = config::atual();
        nova.servidor_url = url;
        if let Err(e) = config::salvar(nova.clone()) {
            self.status_url = Some((true, format!("Não salvei: {e:#}")));
            return;
        }
        self.cfg_url = nova.servidor_url.unwrap_or_default();
        let servidor = config::url_servidor();
        if servidor == self.servidor {
            self.status_url = Some((false, "Configurações salvas.".into()));
            return;
        }
        self.servidor = servidor;
        self.conectado = false;
        self.erro_conexao = None;
        self.status_url = Some((false, format!("Configurações salvas. Conectando a {}...", self.servidor)));
    }

    // ============================================================ telas ===

    fn view(&self) -> Element<'_, Message> {
        let corpo = match self.aba {
            Aba::Inicio => self.view_inicio(),
            Aba::Configuracoes if self.desbloqueado => self.view_configuracoes(),
            Aba::Configuracoes => self.view_senha(),
        };
        let base = column![self.view_cabecalho(), container(corpo).padding(20).width(Fill).height(Fill)];
        // Camadas por cima, uma sobre a outra; clicar fora fecha a de cima.
        let mut camadas: Vec<Element<'_, Message>> = vec![base.into()];
        if self.historico_aberto && !self.usa_balanca() {
            let p = painel(self.view_historico()).width(560).max_height(600);
            camadas.push(camada(p, Posicao::Topo, Message::FecharHistorico));
        }
        if self.dados_op_aberto {
            let p = painel(self.view_dados_op_geral()).width(Fill).height(Fill).max_width(1400);
            camadas.push(camada(p, Posicao::Cheia, Message::FecharDadosOp));
        }
        if let Some(c) = &self.checklist_aberta {
            camadas.push(camada(painel(view_checklist(c)).width(760).max_height(760), Posicao::Centro, Message::FecharChecklist));
        }
        if let Some(a) = &self.imagem_aberta {
            camadas.push(camada(painel(self.view_imagem(a)).width(Fill).height(Fill), Posicao::Cheia, Message::FecharImagem));
        }
        if camadas.len() == 1 {
            return camadas.remove(0);
        }
        Stack::with_children(camadas).into()
    }

    fn view_cabecalho(&self) -> Element<'_, Message> {
        // Ex.: "INJEÇÃO - MAQUINA 8" (a injetora só no terminal de Injeção, onde é fixa).
        let titulo = match (self.tipo, &self.injetora) {
            (None, _) => "Tipo de terminal não definido".to_string(),
            (Some(TipoTerminal::Injecao), Some(m)) => format!("{} - {m}", TipoTerminal::Injecao).to_uppercase(),
            (Some(t), _) => t.to_string().to_uppercase(),
        };
        let mut abas = row![].spacing(4).align_y(Center);
        for (aba, rotulo) in [(Aba::Inicio, "Início"), (Aba::Configuracoes, "Configurações")] {
            let estilo: EstiloBotao = if self.aba == aba { button::primary } else { button::text };
            abas = abas.push(button(text(rotulo).size(15)).padding([6, 16]).style(estilo).on_press(Message::Aba(aba)));
        }
        abas = abas.push(
            button(text(if self.escuro { "Tema claro" } else { "Tema escuro" }).size(13))
                .on_press(Message::AlternarTema)
                .style(button::text),
        );
        // Os dois lados com a mesma largura deixam o operador no centro da barra.
        let topo = row![container(text(titulo).size(24).font(negrito())).width(Fill)]
            .push(self.view_operador_topo())
            .push(
                container(row![self.view_indicador_conexao(), abas].spacing(16).align_y(Center))
                    .width(Fill)
                    .align_x(Horizontal::Right),
            )
            .spacing(16)
            .align_y(Center);

        container(topo)
            .padding([10, 20])
            .width(Fill)
            .style(|t: &Theme| {
                let p = t.extended_palette();
                container::Style {
                    background: Some(Background::Color(p.background.weak.color)),
                    border: Border { color: p.background.strong.color, width: 1.0, radius: 0.0.into() },
                    ..container::Style::default()
                }
            })
            .into()
    }

    /// Bolinha verde/vermelha + texto do estado da conexão.
    fn view_indicador_conexao(&self) -> Element<'_, Message> {
        let conectado = self.conectado;
        let bolinha = container(space().width(10).height(10)).style(move |t: &Theme| {
            let p = t.extended_palette();
            let cor = if conectado { p.success.base.color } else { p.danger.base.color };
            container::Style {
                background: Some(Background::Color(cor)),
                border: Border { radius: 5.0.into(), ..Border::default() },
                ..container::Style::default()
            }
        });
        let rotulo = if conectado { "Conectado" } else { "Sem conexão" };
        row![bolinha, column![text(rotulo).size(13), text(self.servidor.as_str()).size(11).style(text::secondary)]]
            .spacing(8)
            .align_y(Center)
            .into()
    }

    fn view_inicio(&self) -> Element<'_, Message> {
        // Avisos (a conexão em si já aparece na barra superior); some quando não há nenhum.
        let mut col = column![].spacing(8).align_x(Center);
        let tem_aviso = self.tipo.is_none() || (!self.conectado && self.erro_conexao.is_some());
        if self.tipo.is_none() {
            col = col.push(
                text("Defina o tipo deste terminal na aba Configurações.").size(16).style(text::warning),
            );
        }
        if let (false, Some(e)) = (self.conectado, &self.erro_conexao) {
            col = col.push(text(e.as_str()).size(12).style(text::secondary));
        }
        let topo = tem_aviso
            .then(|| container(col).padding(16).width(Fill).center_x(Fill).style(container::rounded_box));
        if !self.usa_balanca() {
            // Injeção: o operador fica na barra superior; a produção ocupa a largura toda.
            return scrollable(column![].push(topo).push(self.view_producao()).spacing(16)).spacing(8).into();
        }
        if !self.tipo.is_some_and(TipoTerminal::usa_injetora) {
            let corpo = column![].push(topo).push(row![self.view_peso(), self.view_dados_balanca()].spacing(16)).spacing(16);
            return scrollable(corpo).spacing(8).into();
        }
        // Produção da injetora em 2/3 da largura; o resto empilhado no 1/3 da esquerda.
        // Cada lado rola sozinho.
        let lateral = column![].push(topo).push(self.view_peso()).push(self.view_dados_balanca()).spacing(16);
        row![
            scrollable(lateral).spacing(8).width(FillPortion(1)).height(Fill),
            scrollable(self.view_producao()).spacing(8).width(FillPortion(2)).height(Fill),
        ]
        .spacing(16)
        .into()
    }

    /// Estado do leitor RFID: (texto, estilo, tudo certo?).
    fn estado_leitor(&self) -> (String, EstiloTexto, bool) {
        let r = &self.rfid;
        let leitor = rfid::leitor();
        match (&r.erro, r.conectado) {
            (Some(e), _) => (format!("Leitor RFID: {e}"), text::danger, false),
            (None, Some(true)) => (format!("Leitor conectado ({leitor})"), text::success, true),
            (None, Some(false)) => (format!("Leitor RFID não encontrado ({leitor}). Ligue-o em qualquer porta USB."), text::danger, false),
            (None, None) => ("Procurando o leitor RFID...".into(), text::secondary, true),
        }
    }

    /// Operador ativo no centro da barra superior (só Injeção); clicar abre o histórico.
    fn view_operador_topo(&self) -> Option<Element<'_, Message>> {
        if self.usa_balanca() {
            return None;
        }
        let ativo = operador::ativo(&self.turnos);
        let nome = ativo.map_or_else(|| "Nenhum operador".to_string(), |t| t.nome.to_uppercase());
        // Embaixo do nome: o aviso mais importante, senão há quanto tempo está ativo.
        let ultima = self.rfid.tags.front();
        let falhou = ultima.filter(|l| matches!(l.dono, Dono::NaoRegistrada | Dono::Erro(_)));
        let (estado_leitor, _, leitor_ok) = self.estado_leitor();
        let (linha, estilo): (String, EstiloTexto) = if let Some(l) = falhou {
            let motivo = if matches!(l.dono, Dono::NaoRegistrada) { "Tag não registrada" } else { "Não consegui identificar a tag" };
            (format!("{motivo} ({})", l.tag), text::danger)
        } else if !leitor_ok {
            (estado_leitor, text::danger)
        } else if let Some(l) = ultima.filter(|l| matches!(l.dono, Dono::Buscando)) {
            (format!("Buscando a tag {}...", l.tag), text::secondary)
        } else if let Some(t) = ativo {
            (format!("Ativo há {} · desde {}", operador::duracao(t.duracao(self.agora)), hora(t.inicio)), text::secondary)
        } else {
            ("Passe a tag no leitor".into(), text::secondary)
        };
        let conteudo = column![
            text(format!("Operador: {nome}")).size(18).font(negrito()),
            text(linha).size(12).style(estilo),
        ]
        .spacing(2)
        .align_x(Center);
        let estilo_botao: EstiloBotao = if self.historico_aberto { button::secondary } else { button::text };
        Some(
            button(conteudo)
                .padding([4, 16])
                .style(estilo_botao)
                .on_press(Message::AlternarHistorico)
                .into(),
        )
    }

    /// Histórico de operadores: quem ficou ativo, de quando a quando e por quanto tempo.
    fn view_historico(&self) -> Element<'_, Message> {
        let (estado, estilo, _) = self.estado_leitor();
        let mut col = column![
            row![
                text("Histórico de operadores").size(18).font(negrito()),
                space::horizontal(),
                button(text("Fechar").size(13)).padding([4, 12]).style(button::secondary).on_press(Message::FecharHistorico),
            ]
            .align_y(Center),
            text(estado).size(12).style(estilo),
        ]
        .spacing(10);
        if let Some(e) = &self.erro_turnos {
            col = col.push(text(e.as_str()).size(12).style(text::danger));
        }
        if self.turnos.is_empty() {
            col = col.push(text("Nenhum operador registrado ainda.").size(14).style(text::secondary));
        }
        for t in self.turnos.iter().rev() {
            let periodo = match t.fim {
                Some(f) => format!("{} → {}", hora(t.inicio), hora(f)),
                None => format!("{} → agora", hora(t.inicio)),
            };
            let tempo = text(operador::duracao(t.duracao(self.agora))).size(18).font(negrito());
            let tempo = if t.fim.is_none() { tempo.style(text::success) } else { tempo };
            col = col.push(
                container(
                    row![
                        column![
                            text(t.nome.as_str()).size(15).font(negrito()),
                            text(format!("CPF {}", operador::cpf(&t.cpf))).size(12).style(text::secondary),
                        ]
                        .spacing(2),
                        space::horizontal(),
                        column![tempo, text(periodo).size(12).style(text::secondary)].spacing(2).align_x(Horizontal::Right),
                    ]
                    .align_y(Center),
                )
                .padding([8, 12])
                .width(Fill)
                .style(container::rounded_box),
            );
        }
        // Leituras recentes, para conferir tags que não viraram operador.
        if !self.rfid.tags.is_empty() {
            col = col.push(text(format!("Últimas leituras ({} no total)", self.rfid.total)).size(13).font(negrito()));
            for l in &self.rfid.tags {
                let quem: Element<'_, Message> = match &l.dono {
                    Dono::Achado(o) if !o.ativo => {
                        text(format!("{} (funcionário desligado)", o.nome)).size(13).style(text::warning).into()
                    }
                    Dono::Achado(o) => text(o.nome.as_str()).size(13).into(),
                    Dono::NaoRegistrada => text(format!("Tag não registrada ({})", l.tag)).size(13).style(text::danger).into(),
                    Dono::Erro(e) => text(format!("Tag {}: {e}", l.tag)).size(13).style(text::danger).into(),
                    Dono::Buscando => text(format!("Tag {} (buscando...)", l.tag)).size(13).style(text::secondary).into(),
                };
                col = col.push(row![quem, space::horizontal(), text(l.quando.as_str()).size(12).style(text::secondary)].spacing(8));
            }
        }
        scrollable(col).spacing(8).into()
    }

    /// Injetora (escolha ou a do terminal) e o que está sendo produzido nela.
    fn view_producao(&self) -> Element<'_, Message> {
        let estado: Element<'_, Message> = match (&self.erro_producao, self.carregando) {
            (_, true) => text("Buscando no servidor...").size(13).style(text::secondary).into(),
            (Some(e), false) => text(format!("Não consegui buscar: {e}")).size(13).style(text::danger).into(),
            (None, false) => space().into(),
        };
        let atualizar = button(text("Atualizar").size(13))
            .padding([4, 12])
            .style(button::secondary)
            .on_press_maybe((!self.carregando).then_some(Message::AtualizarProducao));
        let cabecalho = if self.tipo == Some(TipoTerminal::Pesagem) {
            // Na Pesagem a injetora é escolhida aqui.
            let lista = pick_list(self.maquinas.as_slice(), self.injetora.clone(), Message::Injetora)
                .placeholder(if self.maquinas.is_empty() { "Nenhuma injetora carregada" } else { "Escolha a injetora" })
                .text_size(16)
                .padding([8, 12]);
            row![text("Produção na injetora").size(18).font(negrito()), lista, estado, space::horizontal(), atualizar]
        } else {
            // Injeção: títulos dos cartões do Trello (um embaixo do outro) e, ao lado, os Dados P/ OP.
            let cartoes = self.painel.as_ref().map_or(&[][..], |p| p.cartoes.as_slice());
            let titulos: Element<'_, Message> = if cartoes.is_empty() {
                text("Nenhum cartão no Trello").size(17).style(text::secondary).into()
            } else {
                Column::with_children(cartoes.iter().map(|c| text(c.as_str()).size(17).font(negrito()).into()))
                    .spacing(4)
                    .into()
            };
            let tem_produto = self.painel.as_ref().is_some_and(|p| p.ops.iter().any(|o| !o.itens.is_empty()));
            row![
                titulos,
                button(text("Dados Op").size(15))
                    .padding([8, 18])
                    .style(button::primary)
                    .on_press_maybe(tem_produto.then_some(Message::AbrirDadosOp)),
                estado,
                space::horizontal(),
                atualizar,
            ]
        }
        .spacing(16)
        .align_y(Center);

        let mut col = column![cabecalho].spacing(14);
        match (&self.injetora, &self.painel) {
            (None, _) if self.tipo == Some(TipoTerminal::Injecao) => {
                col = col.push(text("Defina a injetora deste terminal na aba Configurações.").size(15).style(text::warning));
            }
            (None, _) => col = col.push(text("Escolha a injetora para ver o que está sendo produzido.").size(15)),
            (Some(_), None) => {}
            (Some(_), Some(p)) => col = col.push(self.view_painel(p)),
        }
        container(col).padding(20).width(Fill).style(container::rounded_box).into()
    }

    fn view_painel<'a>(&self, p: &'a Painel) -> Column<'a, Message> {
        let mut col = column![].spacing(14);
        if !p.ops.is_empty() {
            let tempo: Element<'a, Message> = if p.tem_mo() {
                let mut r = row![
                    dado("Tempo total para produção", producao::duracao(p.horas_total())),
                    dado("Tempo restante", producao::duracao(p.horas_restantes())),
                ]
                .spacing(32)
                .align_y(Center);
                let sem = p.linhas_sem_mo();
                if sem > 0 {
                    r = r.push(
                        text(format!("{sem} produto(s) sem MO na composição não entram no tempo."))
                            .size(12)
                            .style(text::warning),
                    );
                }
                r.into()
            } else {
                text("Sem insumo de mão de obra (MO) na composição: tempo de produção não calculado.")
                    .size(13)
                    .style(text::warning)
                    .into()
            };
            col = col.push(tempo);
        }
        for op in &p.ops {
            // "GERAL" mostra todos os itens da OP; o nome de um item mostra só ele.
            let escolhido = self.item_op.get(&op.codigo).copied().filter(|&i| i < op.itens.len());
            let aba = |rotulo: String, valor: Option<usize>| {
                let estilo: EstiloBotao = if escolhido == valor { button::primary } else { button::secondary };
                button(text(rotulo).size(14)).padding([6, 14]).style(estilo).on_press(Message::ItemOp(op.codigo, valor)).into()
            };
            let abas = std::iter::once(aba("GERAL".into(), None)).chain(op.itens.iter().enumerate().map(|(i, l)| {
                let nome = if l.descricao.is_empty() { l.codigo_proprio.clone() } else { l.descricao.clone() };
                aba(nome, Some(i))
            }));
            let mut ident = row![text(format!("OP {}", op.codigo)).size(17).font(negrito())].spacing(10).align_y(Center);
            if !op.dt_entrega.is_empty() {
                ident = ident.push(text(format!("Entrega {}", producao::data(&op.dt_entrega))).size(13).style(text::secondary));
            }
            let titulo = row![ident, iced::widget::Row::with_children(abas).spacing(8).width(Fill).wrap()]
                .spacing(20)
                .align_y(Center);
            let mut c = column![titulo].spacing(12);
            // Na Injeção os títulos dos cartões já estão no cabeçalho da produção.
            if self.tipo != Some(TipoTerminal::Injecao) {
                c = c.push(text(op.cartao.as_str()).size(12).style(text::secondary));
            }
            let mostrados: Vec<(usize, &Linha)> =
                op.itens.iter().enumerate().filter(|(i, _)| escolhido.is_none_or(|e| e == *i)).collect();
            let linhas: Vec<&Linha> = mostrados.iter().map(|&(_, l)| l).collect();
            c = c.push(view_resumo(&linhas));
            // Com vários itens no GERAL, cada item mostra também as quantidades dele.
            let por_item = linhas.len() > 1;
            for (i, l) in mostrados {
                let aberto = self.insumos_abertos.contains(&(op.codigo, i));
                c = c.push(view_linha(l, por_item, (op.codigo, i), aberto, self.grade_volumes, self.janela_volumes.get(&(op.codigo, i)).copied().unwrap_or(0)));
            }
            col = col.push(container(c).padding(14).width(Fill).style(container::bordered_box));
        }
        for aviso in &p.avisos {
            col = col.push(text(aviso.as_str()).size(13).style(text::warning));
        }
        col
    }

    /// Peso em tempo real, bem grande.
    fn view_peso(&self) -> Element<'_, Message> {
        let l = &self.leituras;
        let (estado, estilo): (String, EstiloTexto) = match (&l.erro, l.aberta, l.total_bytes) {
            (Some(e), _, _) => (format!("Sem balança: {e}"), text::danger),
            (None, true, 0) => (format!("{} aberta, aguardando dados da balança...", self.balanca.porta), text::warning),
            (None, true, _) => (format!("Recebendo de {} a {} baud", self.balanca.porta, self.balanca.baud), text::success),
            (None, false, _) => (format!("Abrindo {}...", self.balanca.porta), text::secondary),
        };
        let peso = match &l.peso {
            Some(p) => format!("{:.3} {}", p.valor, p.unidade.as_deref().unwrap_or("kg")),
            None => "--,---".into(),
        };
        let col = column![
            text("Peso").size(18).font(negrito()),
            container(text(peso).size(72).font(negrito())).width(Fill).center_x(Fill).padding([24, 0]),
            text(estado).size(13).style(estilo),
        ]
        .spacing(8);
        container(col).padding(20).width(Fill).style(container::rounded_box).into()
    }

    /// O que chegou da balança, cru: para conferir o formato e ajustar a leitura.
    fn view_dados_balanca(&self) -> Element<'_, Message> {
        let l = &self.leituras;
        let mono = |s: String| text(s).size(12).font(Font::MONOSPACE);
        let mut col = column![
            row![
                text("Dados recebidos da balança").size(18).font(negrito()),
                space::horizontal(),
                button(text("Limpar").size(12)).padding([2, 10]).style(button::secondary).on_press(Message::LimparLeituras),
            ]
            .align_y(Center),
            text(format!("{} bytes  ·  {} quadros", l.total_bytes, l.total_quadros)).size(13).style(text::secondary),
        ]
        .spacing(8);

        if l.total_bytes == 0 {
            col = col.push(
                text("Nenhum byte recebido ainda. Confira se a balança está ligada, com a saída serial habilitada, e a velocidade/pedido na aba Configurações.")
                    .size(13),
            );
        } else {
            let crus: Vec<u8> = l.bytes_crus.iter().copied().collect();
            col = col.push(text("Últimos bytes crus (hex)").size(13).font(negrito()));
            col = col.push(mono(balanca::hex(&crus)));
            col = col.push(text("Últimos quadros (texto  ·  hex)").size(13).font(negrito()));
            for q in &l.quadros {
                col = col.push(
                    column![mono(balanca::texto_legivel(q)), text(balanca::hex(q)).size(11).font(Font::MONOSPACE).style(text::secondary)]
                        .spacing(1),
                );
            }
        }
        container(col).padding(20).width(Fill).style(container::rounded_box).into()
    }

    fn view_senha(&self) -> Element<'_, Message> {
        let entrar = button(text(if self.conferindo_senha { "Conferindo..." } else { "Entrar" }))
            .padding([10, 18])
            .style(button::primary)
            .on_press_maybe((!self.conferindo_senha && !self.senha.is_empty()).then_some(Message::Desbloquear));
        let mut col = column![
            text("Configurações protegidas").size(20).font(negrito()),
            text("Digite a senha para continuar.").size(14).style(text::secondary),
            row![
                text_input("Senha", &self.senha)
                    .id(ID_SENHA)
                    .secure(true)
                    .on_input(Message::Senha)
                    .on_submit(Message::Desbloquear)
                    .padding(10)
                    .width(Fill),
                entrar,
            ]
            .spacing(8)
            .align_y(Center),
            text(format!("A senha é conferida no servidor ({}).", self.servidor)).size(12).style(text::secondary),
        ]
        .spacing(12)
        .width(420);
        if let Some(e) = &self.erro_senha {
            col = col.push(text(e.as_str()).size(13).style(text::danger));
        }
        center(container(col).padding(24).style(container::rounded_box)).into()
    }

    fn view_configuracoes(&self) -> Element<'_, Message> {
        let status = |s: &Option<(bool, String)>| -> Option<Element<'_, Message>> {
            s.as_ref().map(|(erro, msg)| {
                let estilo: EstiloTexto = if *erro { text::danger } else { text::success };
                text(msg.clone()).size(13).style(estilo).into()
            })
        };

        // ---- Tipo de terminal
        let mut opcoes = row![].spacing(8);
        for t in TipoTerminal::TODOS {
            let atual = self.tipo == Some(t);
            let estilo: EstiloBotao = if atual { button::primary } else { button::secondary };
            opcoes = opcoes.push(
                button(text(t.to_string()).size(15).width(Fill).align_x(Center))
                    .padding([10, 16])
                    .width(Fill)
                    .style(estilo)
                    .on_press(Message::CfgTipo(t)),
            );
        }
        let mut tipo = column![
            text("Tipo de terminal").size(18).font(negrito()),
            text("Área em que este terminal trabalha. A escolha é salva na hora.").size(13).style(text::secondary),
            opcoes,
        ]
        .spacing(8);
        if let Some(s) = status(&self.status_tipo) {
            tipo = tipo.push(s);
        }

        // ---- Servidor
        let digitado = config::normalizar_url(&self.cfg_url);
        let mudou_url = digitado.as_ref().is_ok_and(|u| *u != config::atual().servidor_url);
        let conexao = if self.conectado {
            text(format!("Conectado a {}", self.servidor)).size(13).style(text::success)
        } else {
            text(format!("Sem conexão com {}", self.servidor)).size(13).style(text::danger)
        };
        let mut servidor = column![
            text("Servidor").size(18).font(negrito()),
            text("Endereço do biplas_server_claude, sem o /api. Ex.: http://192.168.0.10:3000").size(13).style(text::secondary),
            row![
                text_input(&format!("Vazio = {}", config::url_padrao()), &self.cfg_url)
                    .on_input(Message::CfgUrl)
                    .on_submit(Message::CfgSalvarUrl)
                    .padding(8)
                    .width(420),
                button("Salvar").style(button::primary).on_press_maybe(mudou_url.then_some(Message::CfgSalvarUrl)),
                button("Usar padrão")
                    .style(button::secondary)
                    .on_press_maybe(config::atual().servidor_url.is_some().then_some(Message::CfgUrlPadrao)),
            ]
            .spacing(8)
            .align_y(Center),
            conexao,
        ]
        .spacing(8);
        if let Err(e) = &digitado {
            servidor = servidor.push(text(format!("Endereço inválido: {e}")).size(13).style(text::warning));
        }
        if let Some(s) = status(&self.status_url) {
            servidor = servidor.push(s);
        }

        // ---- Balança
        let detectadas = if self.portas.is_empty() { "nenhuma".to_string() } else { self.portas.join(", ") };
        let mut portas = row![text(format!("Portas encontradas: {detectadas}")).size(13).style(text::secondary)]
            .spacing(6)
            .align_y(Center);
        for p in &self.portas {
            portas = portas.push(
                button(text(p.clone()).size(12)).padding([2, 8]).style(button::secondary).on_press(Message::CfgBalPorta(p.clone())),
            );
        }
        portas = portas.push(button(text("Procurar de novo").size(12)).padding([2, 8]).style(button::text).on_press(Message::AtualizarPortas));
        let padrao = config::porta_balanca_padrao();
        let mut bal = column![
            text("Balança").size(18).font(negrito()),
            text("Porta serial onde a balança está ligada, velocidade e como pedir o peso.").size(13).style(text::secondary),
            row![
                text_input(&format!("Vazio = {}", if padrao.is_empty() { "nenhuma (BALANCA_PORTA)" } else { &padrao }), &self.cfg_bal_porta)
                    .on_input(Message::CfgBalPorta)
                    .on_submit(Message::CfgBalSalvar)
                    .padding(8)
                    .width(200),
                pick_list(balanca::BAUDS, Some(self.cfg_bal_baud), Message::CfgBalBaud).padding(8),
                text("baud").size(13),
                pick_list(Pedido::TODOS, Some(self.cfg_bal_pedido), Message::CfgBalPedido).padding(8),
                button("Salvar").style(button::primary).on_press_maybe(self.balanca_mudou().then_some(Message::CfgBalSalvar)),
            ]
            .spacing(8)
            .align_y(Center),
            portas,
        ]
        .spacing(8);
        if let Some(s) = status(&self.status_balanca) {
            bal = bal.push(s);
        }

        // ---- Injetora (só no terminal de Injeção)
        let injetora = (self.tipo == Some(TipoTerminal::Injecao)).then(|| {
            let mut c = column![
                text("Injetora").size(18).font(negrito()),
                text("Máquina em que este terminal fica (separadores \"MAQUINA N\" do Trello). A escolha é salva na hora.")
                    .size(13)
                    .style(text::secondary),
                row![
                    pick_list(self.maquinas.as_slice(), self.injetora.clone(), Message::CfgInjetora)
                        .placeholder("Escolha a injetora")
                        .padding(8),
                    button(text("Buscar de novo").size(12))
                        .padding([2, 8])
                        .style(button::text)
                        .on_press_maybe((!self.carregando).then_some(Message::AtualizarProducao)),
                ]
                .spacing(8)
                .align_y(Center),
            ]
            .spacing(8);
            if self.maquinas.is_empty() {
                let motivo = match &self.erro_producao {
                    Some(e) => format!("Nenhuma injetora carregada: {e}"),
                    None => "Nenhuma injetora carregada ainda (vem do Trello, pelo servidor).".into(),
                };
                c = c.push(text(motivo).size(13).style(text::warning));
            }
            if let Some(s) = status(&self.status_injetora) {
                c = c.push(s);
            }
            c
        });

        // ---- Fonte
        let pendente = self.cfg_fonte != self.fonte_em_uso;
        let mut fonte_cfg = column![
            text("Fonte").size(18).font(negrito()),
            text(format!(
                "Fonte do programa. A escolha é salva na hora e vale ao reiniciar. Padrão: {}.",
                config::FONTE_PADRAO
            ))
            .size(13)
            .style(text::secondary),
            row![
                pick_list(self.fontes.as_slice(), Some(self.cfg_fonte.clone()), Message::CfgFonte)
                    .padding(8)
                    .width(360),
                button("Usar padrão").style(button::secondary).on_press_maybe(
                    (self.cfg_fonte != config::FONTE_PADRAO).then(|| Message::CfgFonte(config::FONTE_PADRAO.into())),
                ),
                button("Reiniciar agora").style(button::primary).on_press_maybe(pendente.then_some(Message::Reiniciar)),
            ]
            .spacing(8)
            .align_y(Center),
            text("Exemplo: INJEÇÃO - MAQUINA 8  ·  Peso 12,345 kg  ·  0123456789")
                .size(16)
                .font(self.amostra_fonte),
        ]
        .spacing(8);
        if let Some(s) = status(&self.status_fonte) {
            fonte_cfg = fonte_cfg.push(s);
        }

        let rodape = row![
            text(format!(
                "Computador: {}  ·  Configurações guardadas em {}",
                config::maquina(),
                config::caminho().display()
            ))
            .size(12)
            .style(text::secondary),
            space::horizontal(),
            button(text("Bloquear").size(13)).style(button::secondary).on_press(Message::Bloquear),
        ]
        .align_y(Center);

        fn cartao(c: Column<'_, Message>) -> container::Container<'_, Message> {
            container(c).padding(16).width(Fill).style(container::rounded_box)
        }
        let mut col = column![cartao(tipo)].spacing(16);
        if let Some(c) = injetora {
            col = col.push(cartao(c));
        }
        if self.usa_balanca() {
            col = col.push(cartao(bal));
        }
        scrollable(col.push(cartao(servidor)).push(cartao(fonte_cfg)).push(rodape)).spacing(8).into()
    }
}

/// Rótulo pequeno em cima e valor em destaque.
fn dado<'a>(rotulo: &'a str, valor: String) -> Column<'a, Message> {
    column![text(rotulo).size(11).style(text::secondary), text(valor).size(17).font(negrito())].spacing(2)
}

/// Peso em gramas e em kg, lado a lado: "12,35 g · 0,0124 kg" / "1.250 g · 1,25 kg".
fn peso_fmt(kg: f64) -> String {
    let n = producao::numero;
    let (casas_g, casas_kg) = if kg.abs() < 1.0 { (2, 4) } else { (0, 3) };
    format!("{} g · {} kg", n(kg * 1000.0, casas_g), n(kg, casas_kg))
}

/// "2100080 · ESTOJO PEQUENO" (só a descrição se não houver código).
fn nome_item(l: &Linha) -> String {
    if l.codigo_proprio.is_empty() { l.descricao.clone() } else { format!("{} · {}", l.codigo_proprio, l.descricao) }
}

/// Quantidades e tempos dos itens mostrados (todos no GERAL, ou o escolhido), em
/// duas linhas com as colunas alinhadas: pedido/feito/falta e, embaixo, os tempos.
fn view_resumo<'a>(linhas: &[&'a Linha]) -> Element<'a, Message> {
    const COLUNA: f32 = 280.0;
    let n = producao::numero;
    let soma = |f: fn(&Linha) -> f64| linhas.iter().map(|l| f(l)).sum::<f64>();
    let (quant, feito, falta) = (soma(|l| l.quant), soma(|l| l.feito), soma(Linha::falta));
    let pct = if quant > 0.0 { format!(" ({:.0}%)", 100.0 * feito / quant) } else { String::new() };
    let pecas = row![
        dado("Pedido total", format!("{} pç", n(quant, 3))).width(COLUNA),
        dado("Feito parcial", format!("{} pç{pct}", n(feito, 3))).width(COLUNA),
        dado("Falta produzir", format!("{} pç", n(falta, 3))).width(COLUNA),
    ];
    let sem_mo = linhas.iter().filter(|l| !l.tem_mo()).count();
    let tempo = |f: fn(&Linha) -> f64| {
        if sem_mo == linhas.len() { "sem MO".to_string() } else { producao::duracao(soma(f)) }
    };
    let mut tempos = row![
        dado("Tempo total", tempo(Linha::horas_total)).width(COLUNA),
        dado("Tempo realizado", tempo(Linha::horas_feitas)).width(COLUNA),
        dado("Tempo restante", tempo(Linha::horas_restantes)).width(COLUNA),
    ]
    .align_y(Center);
    if sem_mo == linhas.len() {
        tempos = tempos.push(text("Sem insumo de mão de obra (MO) na composição.").size(12).style(text::warning));
    } else if sem_mo > 0 {
        tempos = tempos.push(text(format!("{sem_mo} item(ns) sem MO não entram no tempo.")).size(12).style(text::warning));
    }
    // Peso = peças × peso líquido da peça (do cadastro); itens sem peso ficam de fora.
    let sem_peso = linhas.iter().filter(|l| l.peso_un <= 0.0).count();
    let peso = |f: fn(&Linha) -> f64| {
        if sem_peso == linhas.len() { "sem peso".to_string() } else { peso_fmt(soma(f)) }
    };
    let mut pesos = row![
        dado("Peso total", peso(|l| l.quant * l.peso_un)).width(COLUNA),
        dado("Peso consumido", peso(|l| l.feito * l.peso_un)).width(COLUNA),
        dado("Peso restante", peso(|l| l.falta() * l.peso_un)).width(COLUNA),
    ]
    .align_y(Center);
    if sem_peso == linhas.len() {
        pesos = pesos.push(text("Peso líquido não cadastrado no produto.").size(12).style(text::warning));
    } else if sem_peso > 0 {
        pesos = pesos.push(text(format!("{sem_peso} item(ns) sem peso cadastrado não entram no peso.")).size(12).style(text::warning));
    }

    let mut col = column![].spacing(10);
    // Um item só (escolhido, ou a OP tem um item): código e nome dele em cima do resumo.
    // Logo abaixo dele, os botões das checklists e da FIQI.
    if let [l] = linhas {
        col = col.push(text(nome_item(l)).size(20).font(negrito()));
        if let SituacaoDadosOp::Cadastrado(d) = &l.dados_op {
            col = col.push(links_dados_op(d));
        }
    }
    col.push(pecas).push(tempos).push(pesos).into()
}

/// Um item da OP. `com_quantidades`: mostra também pedido/feito/falta/tempos dele
/// (no GERAL com vários itens; senão já estão no resumo da OP).
/// `chave`: (OP, posição do item), para abrir/esconder a tabela de insumos (`insumos_aberto`)
/// e trocar a janela (`janela`) da tabela "Volumes lançados" (`grade`: linhas, colunas).
fn view_linha(
    l: &Linha,
    com_quantidades: bool,
    chave: (i64, usize),
    insumos_aberto: bool,
    grade: (usize, usize),
    janela: usize,
) -> Element<'_, Message> {
    let n = producao::numero;
    let peso = |kg: f64| if l.peso_un > 0.0 { peso_fmt(kg) } else { "sem peso".into() };
    let pct = if l.quant > 0.0 { format!(" ({:.0}%)", 100.0 * l.feito / l.quant) } else { String::new() };
    let peso_pc = column![
        text("Peso/pç").size(13).style(text::secondary),
        text(peso(l.peso_un)).size(17).font(negrito())
    ]
    .spacing(2);
    let mut dados = row![peso_pc].spacing(28);
    // Ao lado do peso/pç: criticidade e volume (dos Dados P/ OP).
    if let SituacaoDadosOp::Cadastrado(d) = &l.dados_op {
        dados = dados
            .push(dado("Criticidade", d.criticidade.to_string()))
            .push(dado("Quant p/ volume", format!("{} pç", n(d.qtd_volume, 3))))
            .push(dado("Tipo volume", d.tipo_volume.clone()));
    }
    if com_quantidades {
        dados = dados
            .push(dado("Peso total", peso(l.peso_total())))
            .push(dado("Pedido total", format!("{} pç", n(l.quant, 3))))
            .push(dado("Feito parcial", format!("{} pç{pct}", n(l.feito, 3))))
            .push(dado("Falta", format!("{} pç", n(l.falta(), 3))));
    }
    if com_quantidades && l.tem_mo() {
        dados = dados.push(dado("Tempo total", producao::duracao(l.horas_total())));
        dados = dados.push(dado("Tempo restante", producao::duracao(l.horas_restantes())));
    }

    let cab = |s: &'static str| text(s).size(12).font(negrito());
    let cel = |s: String| text(s).size(13);
    // MO: as colunas de consumo viram tempo e não há estoque.
    let estoque = move |v: Option<f64>, i: &Insumo| match v {
        _ if i.mao_de_obra => "—".to_string(),
        Some(e) => n(e, 3),
        None => "fora do cadastro".into(),
    };
    let falta = l.falta();
    let colunas = [
        table::column(cab("Insumo"), move |i: &Insumo| {
            let nome = if i.codigo_proprio.is_empty() { i.descricao.clone() } else { format!("{} · {}", i.codigo_proprio, i.descricao) };
            cel(nome)
        }),
        table::column(cab("Categoria"), move |i: &Insumo| cel(i.categoria.clone())),
        table::column(cab("Un"), move |i: &Insumo| {
            cel(if i.unidade.is_empty() && i.mao_de_obra { "h".into() } else { i.unidade.clone() })
        }),
        table::column(cab("Consumo/pç"), move |i: &Insumo| cel(n(i.consumo_pc, 6))).align_x(Horizontal::Right),
        table::column(cab("Consumo na OP"), move |i: &Insumo| {
            cel(if i.mao_de_obra { producao::duracao(i.consumo_op) } else { n(i.consumo_op, 3) })
        })
        .align_x(Horizontal::Right),
        table::column(cab("Estoque (sistema)"), move |i: &Insumo| cel(estoque(i.estoque, i))).align_x(Horizontal::Right),
        table::column(cab("Consumo do feito parcial"), move |i: &Insumo| {
            cel(if i.mao_de_obra { producao::duracao(i.consumo_feito) } else { n(i.consumo_feito, 3) })
        })
        .align_x(Horizontal::Right),
        table::column(cab("Estoque real"), move |i: &Insumo| {
            // Vermelho: o estoque real não cobre o que falta produzir desta linha.
            let curto = !i.mao_de_obra && i.estoque_real.is_some_and(|e| e < falta * i.consumo_pc);
            let t = cel(estoque(i.estoque_real, i));
            if curto { t.style(text::danger) } else { t }
        })
        .align_x(Horizontal::Right),
    ];
    // Tabela de insumos: escondida por padrão, abre/fecha no botão.
    let rotulo = if insumos_aberto { "▾ Esconder insumos" } else { "▸ Mostrar insumos" };
    let alternar = button(text(format!("{rotulo} ({})", l.insumos.len())).size(13))
        .padding([4, 10])
        .style(button::secondary)
        .on_press(Message::AlternarInsumos(chave.0, chave.1));
    let insumos: Option<Element<'_, Message>> = if l.insumos.is_empty() {
        Some(text("Produto sem insumos na composição da OP.").size(13).style(text::warning).into())
    } else if insumos_aberto {
        Some(table(colunas, l.insumos.iter()).padding_x(8).padding_y(4).width(Fill).into())
    } else {
        None
    };
    // Sem as quantidades (item sozinho), o nome e os botões já estão em cima do resumo da OP.
    let mut col = column![].spacing(8);
    if com_quantidades {
        col = col.push(text(nome_item(l)).size(15).font(negrito()));
        if let SituacaoDadosOp::Cadastrado(d) = &l.dados_op {
            col = col.push(links_dados_op(d));
        }
    }
    col = col.push(dados);
    match &l.dados_op {
        SituacaoDadosOp::SemBusca => {}
        SituacaoDadosOp::SemCadastro => {
            col = col.push(text("Produto sem Dados P/ OP cadastrados no Panorama (tela Qualidade).").size(13).style(text::warning));
        }
        SituacaoDadosOp::Cadastrado(d) if !d.atencoes.is_empty() => col = col.push(view_atencoes(&d.atencoes)),
        SituacaoDadosOp::Cadastrado(_) => {}
    }
    if !l.insumos.is_empty() {
        col = col.push(alternar);
    }
    if let Some(t) = insumos {
        col = col.push(t);
    }
    col.push(view_volumes(l, chave, grade, janela)).into()
}

/// Opções de linhas (por coluna) e colunas (por janela) da tabela "Volumes lançados".
const VOLUMES_LINHAS: &[usize] = &[5, 10, 15, 20, 25, 30, 40, 50];
const VOLUMES_COLUNAS: &[usize] = &[1, 2, 3, 4, 5, 6];

/// Situação de um volume para a Qualidade.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Qualidade {
    /// Deve ser verificado e ainda não foi (vermelho).
    Verificar,
    /// Já verificado (verde).
    Verificado,
    /// Não precisa (cinza).
    Dispensado,
}

fn bolinha<'a>(q: Qualidade) -> Element<'a, Message> {
    let t = text("●").size(15);
    match q {
        Qualidade::Verificar => t.style(text::danger),
        Qualidade::Verificado => t.style(text::success),
        Qualidade::Dispensado => t.style(text::secondary),
    }
    .into()
}

/// Grade gravada nas configurações (padrão 10 linhas × 3 colunas).
fn grade_volumes() -> (usize, usize) {
    let c = config::atual();
    (c.volumes_linhas.unwrap_or(10).max(1), c.volumes_colunas.unwrap_or(3).max(1))
}

/// Quantas janelas a tabela precisa (pelo menos 1).
fn janelas_volumes(total: usize, (linhas, colunas): (usize, usize)) -> usize {
    total.div_ceil((linhas * colunas).max(1)).max(1)
}

/// Tabela "Volumes lançados": os volumes em `grade.1` colunas de `grade.0` linhas
/// cada (1 a 10, 11 a 20...); o que não cabe vai para as próximas janelas (setas).
fn view_volumes(l: &Linha, (op, item): (i64, usize), grade: (usize, usize), janela: usize) -> Element<'_, Message> {
    let titulo = text("Volumes lançados").size(14).font(negrito());
    let rotulo = |s: &'static str| text(s).size(12).style(text::secondary);
    let mut topo = row![
        titulo,
        rotulo("Linhas"),
        pick_list(VOLUMES_LINHAS, Some(grade.0), Message::VolumesLinhas).text_size(13).padding([2, 8]),
        rotulo("Colunas"),
        pick_list(VOLUMES_COLUNAS, Some(grade.1), Message::VolumesColunas).text_size(13).padding([2, 8]),
    ]
    .spacing(10)
    .align_y(Center);
    if l.volumes.is_empty() {
        return column![topo, text("Nenhum volume lançado ainda.").size(13).style(text::secondary)].spacing(6).into();
    }
    // Janelas: só aparecem quando os volumes não cabem numa.
    let total = janelas_volumes(l.volumes.len(), grade);
    let janela = janela.min(total - 1);
    if total > 1 {
        let seta = |s: &'static str, destino: Option<usize>| {
            button(text(s).size(13))
                .padding([2, 10])
                .style(button::secondary)
                .on_press_maybe(destino.map(|j| Message::JanelaVolumes(op, item, j)))
        };
        topo = topo
            .push(seta("◀", janela.checked_sub(1)))
            .push(text(format!("{}/{} janelas", janela + 1, total)).size(13).font(negrito()))
            .push(seta("▶", (janela + 1 < total).then_some(janela + 1)));
    }

    // Qualidade: pela criticidade e pelo total de volumes previsto para a linha.
    let (previstos, criticidade) = (l.volumes_previstos(), l.criticidade());
    let qualidade = move |n: usize, v: &Volume| match (producao::inspecionar(n, previstos, criticidade), v.verificado) {
        (_, true) => Qualidade::Verificado,
        (true, false) => Qualidade::Verificar,
        (false, false) => Qualidade::Dispensado,
    };
    let legenda = row![
        bolinha(Qualidade::Verificar),
        rotulo("verificar"),
        bolinha(Qualidade::Verificado),
        rotulo("verificado"),
        bolinha(Qualidade::Dispensado),
        rotulo("não precisa"),
        text(match criticidade {
            Some(c) => format!("· criticidade {c} · {previstos} volumes previstos"),
            None => format!("· sem criticidade (só 1º e último) · {previstos} volumes previstos"),
        })
        .size(12)
        .style(text::secondary),
    ]
    .spacing(5)
    .align_y(Center);
    topo = topo.push(legenda);

    let (linhas, colunas) = grade;
    let inicio = janela * linhas * colunas;
    let cab = |s: &'static str| text(s).size(12).font(negrito());
    let cel = |s: String| text(s).size(13);
    let tabelas = l.volumes[inicio..]
        .iter()
        .enumerate()
        .map(|(i, v)| (inicio + i + 1, v))
        .take(linhas * colunas)
        .collect::<Vec<_>>()
        .chunks(linhas)
        .map(|parte| {
            let colunas = [
                table::column(cab("Volume"), move |(i, _): (usize, &Volume)| cel(i.to_string())).align_x(Horizontal::Right),
                table::column(cab("Quant"), move |(_, v): (usize, &Volume)| {
                    cel(format!("{} pç", producao::numero(v.quant, 3)))
                })
                .align_x(Horizontal::Right),
                table::column(cab("Operador"), move |(_, v): (usize, &Volume)| cel(v.operador.clone())),
                table::column(cab("Data/Hora"), move |(_, v): (usize, &Volume)| cel(v.em.clone())),
                table::column(cab("Qualidade"), move |(i, v): (usize, &Volume)| bolinha(qualidade(i, v)))
                    .align_x(Horizontal::Center),
            ];
            container(table(colunas, parte.to_vec()).padding_x(6).padding_y(3)).width(Fill).into()
        })
        .collect::<Vec<Element<'_, Message>>>();
    // Colunas vazias (última janela) completam a grade, para as larguras não mudarem.
    let vazias = colunas.saturating_sub(tabelas.len());
    let tabelas = tabelas.into_iter().chain((0..vazias).map(|_| iced::widget::space().width(Fill).into()));
    column![topo, iced::widget::Row::with_children(tabelas).spacing(16)].spacing(6).into()
}

/// Botões das checklists (criticidade e setup) e da FIQI do produto.
fn links_dados_op(d: &DadosOp) -> Element<'_, Message> {
    let fiqi: Element<'_, Message> = match &d.fiqi {
        Some(f) => button(text(format!("{}  ›", f.nome)).size(15).font(negrito()))
            .padding([2, 8])
            .style(button::secondary)
            .on_press(Message::AbrirDadosOp)
            .into(),
        None => text("Não definida").size(15).style(text::secondary).into(),
    };
    row![
        rotulado("CheckList Criticidade", link_checklist(d.checklist_criticidade.as_ref())),
        rotulado("CheckList Setup", link_checklist(d.checklist_setup.as_ref())),
        rotulado("FIQI", fiqi),
    ]
    .spacing(28)
    .into()
}

fn view_atencoes(atencoes: &str) -> Column<'_, Message> {
    column![
        text("Atenções").size(11).style(text::secondary),
        text(atencoes).size(16).font(negrito()).style(text::warning),
    ]
    .spacing(2)
}

/// Rótulo pequeno em cima de qualquer conteúdo.
fn rotulado<'a>(rotulo: &'a str, conteudo: impl Into<Element<'a, Message>>) -> Column<'a, Message> {
    column![text(rotulo).size(11).style(text::secondary), conteudo.into()].spacing(4)
}

/// Nome da checklist; clicar abre todos os dados dela.
fn link_checklist(c: Option<&Checklist>) -> Element<'_, Message> {
    match c {
        None => text("Não definida").size(15).style(text::secondary).into(),
        Some(c) if !c.encontrada => {
            text(format!("{} (não encontrada no servidor)", c.nome)).size(15).style(text::warning).into()
        }
        Some(c) => button(text(format!("{}  ›", c.nome)).size(15).font(negrito()))
            .padding([2, 8])
            .style(button::secondary)
            .on_press(Message::AbrirChecklist(c.clone()))
            .into(),
    }
}

/// "Versão 3 · atualizada em 10/12/2026 por Maria" (só o que existir).
fn versao(versao: i64, em: &str, por: &str) -> String {
    let mut s = if versao > 0 { format!("Versão {versao}") } else { String::new() };
    if !em.is_empty() {
        s += &format!("{}atualizada em {}", if s.is_empty() { "" } else { " · " }, producao::data(em));
        if !por.is_empty() {
            s += &format!(" por {por}");
        }
    }
    s
}

/// Título de seção e o texto dela (ou "Não preenchido").
fn secao<'a>(titulo: &'a str, conteudo: &'a str) -> Column<'a, Message> {
    let corpo = if conteudo.trim().is_empty() {
        text("Não preenchido").size(14).style(text::secondary)
    } else {
        text(conteudo).size(15)
    };
    column![text(titulo).size(15).font(negrito()), corpo].spacing(4)
}

/// Todos os dados da checklist (só leitura), na camada por cima.
fn view_checklist(c: &Checklist) -> Element<'_, Message> {
    let mut col = column![
        row![
            text(c.nome.as_str()).size(20).font(negrito()),
            space::horizontal(),
            button(text("Fechar").size(13)).padding([4, 12]).style(button::secondary).on_press(Message::FecharChecklist),
        ]
        .spacing(12)
        .align_y(Center),
    ]
    .spacing(12);
    let v = versao(c.versao, &c.atualizado_em, &c.atualizado_por);
    if !v.is_empty() {
        col = col.push(text(v).size(12).style(text::secondary));
    }
    if !c.descricao.is_empty() {
        col = col.push(text(c.descricao.as_str()).size(15));
    }
    let niveis = if c.criticidades.is_empty() {
        "nenhuma".to_string()
    } else {
        c.criticidades.iter().map(i64::to_string).collect::<Vec<_>>().join(", ")
    };
    col = col.push(dado("Chamada nas criticidades", niveis));
    col = col.push(text(format!("Itens ({})", c.itens.len())).size(15).font(negrito()));
    for (i, item) in c.itens.iter().enumerate() {
        let opcoes = if item.opcoes.is_empty() { "—".to_string() } else { item.opcoes.join("  ·  ") };
        col = col.push(
            container(
                row![
                    text(format!("{}.", i + 1)).size(15).font(negrito()).width(32),
                    column![
                        text(item.descricao.as_str()).size(15),
                        text(format!("Respostas: {opcoes}")).size(12).style(text::secondary),
                    ]
                    .spacing(2)
                    .width(Fill),
                ]
                .spacing(8),
            )
            .padding([8, 12])
            .width(Fill)
            .style(container::bordered_box),
        );
    }
    scrollable(col).spacing(8).into()
}

impl App {
    /// Visão geral (só leitura) dos Dados P/ OP de cada produto em produção, com a FIQI completa.
    fn view_dados_op_geral(&self) -> Element<'_, Message> {
        let mut topo = row![
            text("Dados P/ OP").size(22).font(negrito()),
            text(self.injetora.as_deref().unwrap_or_default()).size(15).style(text::secondary),
            space::horizontal(),
        ]
        .spacing(12)
        .align_y(Center);
        if let Some((erro, msg)) = &self.status_arquivo {
            let estilo: EstiloTexto = if *erro { text::danger } else { text::secondary };
            topo = topo.push(text(msg.as_str()).size(13).style(estilo));
        }
        topo = topo.push(button(text("Fechar").size(14)).padding([6, 16]).style(button::secondary).on_press(Message::FecharDadosOp));

        // Cada produto uma vez só, com as OPs em que aparece.
        let mut produtos: Vec<(&Linha, Vec<i64>)> = Vec::new();
        for op in self.painel.iter().flat_map(|p| &p.ops) {
            for l in &op.itens {
                let mesmo = |x: &Linha| (x.cod_produto, &x.codigo_proprio) == (l.cod_produto, &l.codigo_proprio);
                match produtos.iter_mut().find(|(x, _)| mesmo(x)) {
                    Some((_, ops)) if !ops.contains(&op.codigo) => ops.push(op.codigo),
                    Some(_) => {}
                    None => produtos.push((l, vec![op.codigo])),
                }
            }
        }
        let mut col = column![].spacing(16);
        if produtos.is_empty() {
            col = col.push(text("Nada em produção nesta injetora.").size(15).style(text::secondary));
        }
        for (l, ops) in produtos {
            col = col.push(self.view_produto_dados_op(l, &ops));
        }
        column![topo, scrollable(col).spacing(8).height(Fill)].spacing(16).into()
    }

    fn view_produto_dados_op<'a>(&'a self, l: &'a Linha, ops: &[i64]) -> Element<'a, Message> {
        let nome = nome_item(l);
        let ops = ops.iter().map(|o| format!("OP {o}")).collect::<Vec<_>>().join(", ");
        let mut col = column![
            row![text(nome).size(20).font(negrito()).width(Fill), text(ops).size(13).style(text::secondary)]
                .spacing(12)
                .align_y(Center),
        ]
        .spacing(14);
        match &l.dados_op {
            SituacaoDadosOp::SemBusca => {
                col = col.push(text("Dados P/ OP não buscados (veja os avisos da produção).").size(14).style(text::warning));
            }
            SituacaoDadosOp::SemCadastro => {
                col = col.push(
                    text("Produto sem Dados P/ OP cadastrados no Panorama (tela Qualidade).").size(14).style(text::warning),
                );
            }
            SituacaoDadosOp::Cadastrado(d) => {
                col = col.push(
                    row![
                        dado("Criticidade", d.criticidade.to_string()),
                        dado("Quantidade por volume", format!("{} pç", producao::numero(d.qtd_volume, 3))),
                        dado("Tipo de volume", d.tipo_volume.clone()).width(Fill),
                    ]
                    .spacing(28),
                );
                if !d.atencoes.is_empty() {
                    col = col.push(view_atencoes(&d.atencoes));
                }
                col = col.push(
                    row![
                        rotulado("CheckList Criticidade", link_checklist(d.checklist_criticidade.as_ref())).width(Fill),
                        rotulado("CheckList Setup", link_checklist(d.checklist_setup.as_ref())).width(Fill),
                    ]
                    .spacing(28),
                );
                col = col.push(match &d.fiqi {
                    Some(f) => self.view_fiqi(f),
                    None => text("Sem FIQI definida.").size(14).style(text::secondary).into(),
                });
            }
        }
        container(col).padding(16).width(Fill).style(container::rounded_box).into()
    }

    /// FIQI completa: operação, ferramentas, inspeção, observações e fotos/anexos.
    fn view_fiqi<'a>(&'a self, f: &'a Fiqi) -> Element<'a, Message> {
        let mut col = column![
            row![text(format!("FIQI: {}", f.nome)).size(18).font(negrito())]
                .push(text(versao(f.versao, &f.atualizado_em, &f.atualizado_por)).size(12).style(text::secondary))
                .spacing(12)
                .align_y(Center),
        ]
        .spacing(14);
        if !f.encontrada {
            col = col.push(text("Esta FIQI não veio do servidor (foi excluída?).").size(14).style(text::warning));
            return container(col).padding(14).width(Fill).style(container::bordered_box).into();
        }
        col = col.push(secao("Operação", &f.operacao));
        let mut ferramentas = column![text("Ferramentas").size(15).font(negrito())].spacing(4);
        if f.ferramentas.is_empty() {
            ferramentas = ferramentas.push(text("Nenhuma").size(14).style(text::secondary));
        }
        for t in &f.ferramentas {
            ferramentas = ferramentas.push(text(format!("•  {t}")).size(15));
        }
        col = col.push(ferramentas);
        col = col.push(secao("Inspeção", &f.inspecao));
        if !f.observacoes.trim().is_empty() {
            col = col.push(secao("Observações", &f.observacoes));
        }
        let fotos = iced::widget::Row::with_children(f.anexos.iter().map(|a| self.view_anexo(a))).spacing(12).wrap();
        col = col.push(text(format!("Fotos e anexos ({})", f.anexos.len())).size(15).font(negrito()));
        if f.anexos.is_empty() {
            col = col.push(text("Nenhum").size(14).style(text::secondary));
        } else {
            col = col.push(fotos);
        }
        container(col).padding(14).width(Fill).style(container::bordered_box).into()
    }

    /// Miniatura de uma foto (clicar amplia) ou um botão para abrir o arquivo (PDF).
    fn view_anexo<'a>(&'a self, a: &'a Anexo) -> Element<'a, Message> {
        const LARGURA: f32 = 280.0;
        const ALTURA: f32 = 210.0;
        let legenda = if a.descricao.is_empty() { a.nome.as_str() } else { a.descricao.as_str() };
        let caixa = |conteudo: Element<'a, Message>| container(conteudo).width(LARGURA).height(ALTURA).center(LARGURA);
        let topo: Element<'a, Message> = if a.eh_imagem() {
            match self.anexos.get(&a.id) {
                Some(Arquivo::Imagem(h)) => button(image(h.clone()).width(LARGURA).height(ALTURA).content_fit(ContentFit::Contain))
                    .padding(0)
                    .style(button::text)
                    .on_press(Message::AbrirImagem(a.clone()))
                    .into(),
                Some(Arquivo::Erro(e)) => caixa(text(format!("Não consegui carregar: {e}")).size(12).style(text::danger).into())
                    .style(container::bordered_box)
                    .into(),
                Some(Arquivo::Buscando) | None => {
                    caixa(text("Carregando...").size(13).style(text::secondary).into()).style(container::bordered_box).into()
                }
            }
        } else {
            caixa(
                column![
                    text(a.nome.as_str()).size(14).font(negrito()).align_x(Horizontal::Center),
                    button(text("Abrir arquivo").size(13)).padding([4, 12]).style(button::primary).on_press(Message::AbrirArquivo(a.clone())),
                ]
                .spacing(10)
                .align_x(Center)
                .into(),
            )
            .style(container::bordered_box)
            .into()
        };
        column![topo, text(legenda).size(12).width(LARGURA)].spacing(4).into()
    }

    /// Foto ampliada, ocupando a tela.
    fn view_imagem<'a>(&'a self, a: &'a Anexo) -> Element<'a, Message> {
        let mut topo = row![text(a.nome.as_str()).size(16).font(negrito())].spacing(12).align_y(Center);
        if !a.descricao.is_empty() {
            topo = topo.push(text(a.descricao.as_str()).size(14).style(text::secondary));
        }
        topo = topo
            .push(space::horizontal())
            .push(button(text("Fechar").size(14)).padding([6, 16]).style(button::secondary).on_press(Message::FecharImagem));
        let corpo: Element<'a, Message> = match self.anexos.get(&a.id) {
            Some(Arquivo::Imagem(h)) => image(h.clone()).width(Fill).height(Fill).content_fit(ContentFit::Contain).into(),
            _ => center(text("Imagem indisponível").size(15).style(text::secondary)).into(),
        };
        column![topo, corpo].spacing(12).into()
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn janelas_da_tabela_de_volumes() {
        assert_eq!(janelas_volumes(90, (10, 3)), 3);
        assert_eq!(janelas_volumes(91, (10, 3)), 4);
        assert_eq!(janelas_volumes(30, (10, 3)), 1);
        assert_eq!(janelas_volumes(0, (10, 3)), 1);
    }

    /// O nome em `config::FONTE_PADRAO` tem que ser o da família embutida,
    /// senão o iced cai em outra fonte sem avisar.
    #[test]
    fn fonte_embutida_tem_o_nome_padrao() {
        let mut db = fontdb::Database::new();
        db.load_font_data(FONTE_PADRAO_REGULAR.to_vec());
        db.load_font_data(FONTE_PADRAO_NEGRITO.to_vec());
        assert_eq!(db.len(), 2);
        assert!(db.faces().all(|f| f.families.iter().any(|(n, _)| n == config::FONTE_PADRAO)));
    }
}
