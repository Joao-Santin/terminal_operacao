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
    instrucao::{self, Leitura},
    operador::{self, Operador},
    palet::{self, FormPalet, Modo, Palet},
    permissoes::{self, Botao, Cargos, Documento, Funcionario, Permissoes},
    producao::{self, Anexo, Checklist, Dados, Fiqi, Insumo, Linha, OpMaquina, Painel, SituacaoDadosOp, Volume},
    rfid,
    setup::{self, Assinatura, Chave, Conteudo, Doc, Formulario, Preenchida, Vol},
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

/// Mouse, toque e tamanho da janela (para o menu do volume abrir onde clicou).
fn evento_tela(e: iced::Event, _: iced::event::Status, _: iced::window::Id) -> Option<Message> {
    use iced::{Event, mouse, touch, window};
    match e {
        Event::Mouse(mouse::Event::CursorMoved { position }) => Some(Message::Cursor(position)),
        Event::Touch(touch::Event::FingerPressed { position, .. }) => Some(Message::Toque(position)),
        Event::Window(window::Event::Resized(t)) => Some(Message::Tela(t)),
        _ => None,
    }
}

/// Largura do menu de ações do volume.
const LARGURA_MENU: f32 = 320.0;

/// Opção do menu (como o menu do botão direito do Windows): liberada = texto
/// forte e fundo destacado ao passar o mouse; travada = desbotada, sem clique.
fn opcao_menu<'a>(rotulo: String, dica: String, msg: Option<Message>) -> Element<'a, Message> {
    let liberada = msg.is_some();
    let rotulo = text(rotulo).size(15);
    let rotulo = if liberada { rotulo.font(negrito()) } else { rotulo.style(text::secondary) };
    let dica = text(dica).size(11).style(text::secondary);
    button(column![rotulo, dica].spacing(2))
        .padding([8, 12])
        .width(Fill)
        .style(move |t: &Theme, s| {
            let p = t.extended_palette();
            let mut estilo = button::Style {
                background: None,
                text_color: p.background.base.text,
                border: Border { radius: 4.0.into(), ..Border::default() },
                ..button::Style::default()
            };
            if liberada && matches!(s, button::Status::Hovered | button::Status::Pressed) {
                estilo.background = Some(Background::Color(p.primary.weak.color));
                estilo.text_color = p.primary.weak.text;
            }
            if !liberada {
                estilo.text_color = p.background.strong.color;
            }
            estilo
        })
        .on_press_maybe(msg)
        .into()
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

/// Abas dentro de Configurações.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CfgAba {
    Geral,
    Permissoes,
}

/// Clique num botão com regra, esperando a tag de alguém com um dos cargos.
#[derive(Debug)]
struct PedidoPermissao {
    /// O que o botão faz, para executar quando liberar.
    msg: Box<Message>,
    botao: Botao,
    /// Ids dos cargos que podem usar o botão.
    cargos: Vec<String>,
    buscando: bool,
    /// Última recusa ou erro.
    aviso: Option<String>,
}

/// Botão (com possível regra de permissão) que a mensagem representa.
fn botao_de(m: &Message, historico_aberto: bool) -> Option<Botao> {
    Some(match m {
        Message::AbrirDadosOp => Botao::DadosOp,
        Message::AbrirSetup((Doc::Setup, ..)) => Botao::ChecklistSetup,
        Message::AbrirSetup((Doc::Fiqi, ..)) => Botao::FiqiOp,
        Message::AbrirSetup((Doc::Qualidade, ..)) => Botao::VerificarQualidade,
        Message::AbrirPalet(..) => Botao::FecharPalet,
        Message::AlternarRetiradas(..) => Botao::Retiradas,
        Message::AlterarPalet(_) | Message::ApagarPalet(_) => Botao::AlterarRetirada,
        Message::AbrirChecklist(_) => Botao::Checklist,
        Message::AbrirImagem(_) | Message::AbrirArquivo(_) => Botao::Anexo,
        Message::AtualizarProducao => Botao::AtualizarProducao,
        Message::AlternarInsumos(..) => Botao::Insumos,
        Message::VolumesLinhas(_) | Message::VolumesColunas(_) => Botao::GradeVolumes,
        // Só para abrir; fechar é sempre livre.
        Message::AlternarHistorico if !historico_aberto => Botao::HistoricoOperadores,
        Message::AlternarTema => Botao::Tema,
        Message::Injetora(_) => Botao::Injetora,
        _ => return None,
    })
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
    // Permissões dos botões
    CfgAba(CfgAba),
    PermissoesCarregadas(Result<Documento, String>),
    /// Cargos do RH e os funcionários (nomes de quem tem cada cargo).
    Cargos(Result<(Cargos, Vec<Funcionario>), String>),
    /// Marca/desmarca o cargo (id) na regra do botão.
    PermCargo(Botao, String),
    /// Marca/desmarca o cargo (id) entre os que podem assinar a Checklist Setup.
    PermAssinante(Doc, String),
    PermSalvar,
    PermSalva(Result<Documento, String>),
    PermDescartar,
    /// Dono da tag passada para liberar um botão.
    PermissaoTag(Result<Option<(Operador, Cargos)>, String>),
    CancelarPermissao,
    // Documentos assinados de cada OP: Checklist Setup e FIQI (chave = (documento, OP, id))
    /// Botão CHECKLIST SETUP ou FIQI: preencher/assinar (ou ver, se já concluído).
    AbrirSetup(Chave),
    FecharSetup,
    /// Já concluídas das OPs na tela.
    Setups(Doc, Result<HashMap<Chave, Preenchida>, String>),
    /// Resposta do item (posição) da checklist aberta.
    SetupResposta(usize, String),
    SetupObs(String),
    /// Começa (ou cancela) a espera pela tag de quem assina.
    SetupAssinar,
    SetupCancelarAssinatura,
    /// Dono da tag passada para assinar (chave, tag, dono e cargos).
    SetupAssinante(Chave, String, Result<Option<(Operador, Cargos)>, String>),
    SetupConcluir,
    SetupConcluida(Chave, Result<Preenchida, String>),
    // Instrução de operação lida e assinada pelo operador (OP, CPF)
    InstrucoesLidas(Result<HashSet<instrucao::Chave>, String>),
    /// Abre o popup com as OPs que o operador ativo ainda não assinou.
    AbrirLeitura,
    /// Fecha o popup (assina depois, pelo botão da barra superior).
    FecharLeitura,
    /// Começa (ou cancela) a espera pela tag do operador.
    LeituraAssinar,
    LeituraCancelar,
    LeituraAssinada(Result<HashSet<instrucao::Chave>, String>),
    // Menu de ações de um volume (clicar na linha da tabela "Volumes lançados")
    /// Abre o menu do volume da OP onde o mouse está.
    MenuVolume(i64, Vol),
    FecharMenu,
    /// Onde o mouse (ou o dedo) está na janela, para o menu abrir ali.
    Cursor(iced::Point),
    /// Tocou a tela (touch) em tal ponto.
    Toque(iced::Point),
    /// Tamanho da janela, para o menu não sair dela.
    Tela(iced::Size),
    // Palets fechados (volumes retirados da máquina)
    Palets(Result<Vec<Palet>, String>),
    /// "Fechar palet" no menu do volume (OP, volume clicado).
    AbrirPalet(i64, Vol),
    /// Mostra/esconde a relação de palets do item (OP, posição do item).
    AlternarRetiradas(i64, usize),
    AlterarPalet(i64),
    ApagarPalet(i64),
    PaletInicio(usize),
    PaletFim(usize),
    /// Concluir: pede a tag de quem retira (altera, apaga).
    PaletConcluir,
    PaletCancelarTag,
    FecharFormPalet,
    PaletEnviado(Result<(), String>),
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

    /// Permissões dos botões como estão no servidor (`None` = ainda não lidas: tudo livre).
    permissoes: Option<Documento>,
    erro_permissoes: Option<String>,
    /// Edição da aba Gerir permissões (vai para o servidor no "Salvar").
    perm_edicao: Permissoes,
    /// Cargos do RH e funcionários, para a aba Gerir permissões (`None` = buscando).
    cargos: Option<Result<(Cargos, Vec<Funcionario>), String>>,
    status_perm: Option<(bool, String)>,
    salvando_perm: bool,
    cfg_aba: CfgAba,
    /// Senha usada para desbloquear (o servidor pede para gravar as permissões).
    senha_cfg: Option<String>,
    /// Botão esperando a tag de quem tem a permissão.
    pedido_perm: Option<PedidoPermissao>,
    /// Executando o botão já liberado (não pede a tag de novo).
    liberando: bool,
    /// Documentos (Checklist Setup e FIQI) já assinados das OPs na tela.
    setups: HashMap<Chave, Preenchida>,
    /// Erro da última busca de cada documento (sem entrada = deu certo).
    erro_setups: HashMap<Doc, String>,
    /// Documentos cuja busca já deu certo alguma vez.
    setups_lidos: HashSet<Doc>,
    /// Preenchimentos em andamento (ficam se fechar sem concluir).
    formularios: HashMap<Chave, Formulario>,
    /// Documento aberto na tela.
    setup_aberto: Option<Chave>,
    /// "Concluída e salva", ao ver logo depois de concluir.
    status_setup: Option<String>,
    /// Quem já assinou a instrução de operação de qual OP (OP, CPF).
    instrucoes_lidas: HashSet<instrucao::Chave>,
    /// `instrucoes_lidas` já veio do servidor alguma vez.
    instrucoes_lidas_ok: bool,
    /// Trocou o operador: abrir o popup assim que souber o que ele não assinou.
    abrir_leitura: bool,
    /// Popup da instrução de operação para o operador ler e assinar.
    leitura: Option<Leitura>,
    /// Menu de ações aberto: (OP, volume, onde abriu).
    menu: Option<(i64, Vol, iced::Point)>,
    /// Última posição do mouse na janela.
    cursor: iced::Point,
    tela: iced::Size,
    /// Palets fechados das OPs na tela.
    palets: Vec<Palet>,
    /// Itens (OP, posição) com a relação de palets aberta.
    retiradas_abertas: HashSet<(i64, usize)>,
    /// Janela de fechar/alterar/apagar palet.
    form_palet: Option<FormPalet>,
    /// "Palet fechado e salvo" etc. (some ao abrir outra janela de palet).
    status_palet: Option<(bool, String)>,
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
            permissoes: None,
            erro_permissoes: None,
            perm_edicao: Permissoes::default(),
            cargos: None,
            status_perm: None,
            salvando_perm: false,
            cfg_aba: CfgAba::Geral,
            senha_cfg: None,
            pedido_perm: None,
            liberando: false,
            setups: HashMap::new(),
            erro_setups: HashMap::new(),
            setups_lidos: HashSet::new(),
            formularios: HashMap::new(),
            setup_aberto: None,
            status_setup: None,
            instrucoes_lidas: HashSet::new(),
            instrucoes_lidas_ok: false,
            abrir_leitura: false,
            leitura: None,
            menu: None,
            cursor: iced::Point::ORIGIN,
            tela: iced::Size::new(1280.0, 800.0),
            palets: Vec::new(),
            retiradas_abertas: HashSet::new(),
            form_palet: None,
            status_palet: None,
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
        let rfid = || Subscription::run_with(rfid::leitor(), rfid::fluxo).map(Message::Rfid);
        // Mouse e toque: o menu do volume abre onde clicou.
        let mouse = || iced::event::listen_with(evento_tela);
        if !self.usa_balanca() {
            return Subscription::batch([conexao, rfid(), Subscription::run(relogio), mouse()]);
        }
        let balanca = Subscription::run_with(self.balanca.clone(), balanca::fluxo).map(Message::Balanca);
        // Nos outros tipos o leitor RFID só fica ligado enquanto alguém precisa passar a tag.
        let palet = self.form_palet.as_ref().is_some_and(|f| f.esperando_tag);
        if self.pedido_perm.is_some() || self.esperando_assinatura().is_some() || palet {
            return Subscription::batch([conexao, balanca, rfid(), mouse()]);
        }
        Subscription::batch([conexao, balanca, mouse()])
    }

    /// O botão tem regra e a mensagem ainda não foi liberada: guarda a mensagem e
    /// abre o pedido da tag (`None`). Senão devolve a mensagem para seguir.
    fn pedir_permissao(&mut self, msg: Message) -> Option<Message> {
        if self.liberando {
            return Some(msg);
        }
        let Some(botao) = botao_de(&msg, self.historico_aberto) else { return Some(msg) };
        let Some(cargos) = self.permissoes.as_ref().and_then(|d| d.dados.exigidos(botao)) else { return Some(msg) };
        self.pedido_perm = Some(PedidoPermissao {
            msg: Box::new(msg),
            botao,
            cargos: cargos.to_vec(),
            buscando: false,
            aviso: None,
        });
        None
    }

    /// Nomes dos cargos ("Encarregado Injeção ou PPCP"), com o que se sabe do RH.
    fn nomes_cargos(&self, ids: &[String]) -> String {
        let nome = |id: &String| match &self.cargos {
            Some(Ok((c, _))) => c.nome(id),
            _ => id.clone(),
        };
        ids.iter().map(nome).collect::<Vec<_>>().join(" ou ")
    }

    /// Passaram uma tag com um botão esperando: busca o dono.
    fn tag_permissao(&mut self, tag: String) -> Task<Message> {
        let Some(p) = &mut self.pedido_perm else { return Task::none() };
        if p.buscando {
            return Task::none();
        }
        p.buscando = true;
        p.aviso = None;
        Task::perform(permissoes::quem_e_async(self.servidor.clone(), tag), Message::PermissaoTag)
    }

    /// Dono da tag encontrado (ou não): libera o botão se ele tiver um dos cargos.
    fn conferir_permissao(&mut self, r: Result<Option<(Operador, Cargos)>, String>) -> Task<Message> {
        let Some(p) = &self.pedido_perm else { return Task::none() };
        let exigidos = p.cargos.clone();
        let aviso = match r {
            Err(e) => format!("Não consegui identificar a tag: {e}"),
            Ok(None) => "Tag não registrada no RH.".into(),
            Ok(Some((o, _))) if !o.ativo => format!("{} está desligado(a).", o.nome),
            Ok(Some((o, c))) if c.da_pessoa(&o.cpf).iter().any(|x| exigidos.contains(x)) => {
                let p = self.pedido_perm.take().expect("pedido existe");
                self.liberando = true;
                let t = self.update(*p.msg);
                self.liberando = false;
                return t;
            }
            Ok(Some((o, _))) => format!("{} não tem o cargo {}.", o.nome, self.nomes_cargos(&exigidos)),
        };
        if let Some(p) = &mut self.pedido_perm {
            p.buscando = false;
            p.aviso = Some(aviso);
        }
        Task::none()
    }

    /// Documento aberto esperando a tag de quem assina.
    fn esperando_assinatura(&self) -> Option<Chave> {
        let chave = self.setup_aberto?;
        self.formularios.get(&chave).filter(|f| f.assinando).map(|_| chave)
    }

    /// Ids dos cargos que podem assinar o documento.
    fn assinantes(&self, doc: Doc) -> &[String] {
        self.permissoes.as_ref().map_or(&[], |d| d.dados.assinantes(doc.regra()))
    }

    /// Passaram uma tag com um documento esperando a assinatura.
    fn tag_assinatura(&mut self, chave: Chave, tag: String) -> Task<Message> {
        let Some(f) = self.formularios.get_mut(&chave) else { return Task::none() };
        if f.conferindo {
            return Task::none();
        }
        f.conferindo = true;
        f.aviso = None;
        let t = tag.clone();
        Task::perform(permissoes::quem_e_async(self.servidor.clone(), tag), move |r| {
            Message::SetupAssinante(chave, t.clone(), r)
        })
    }

    /// Dono da tag encontrado (ou não): assina se ele tiver um dos cargos.
    fn conferir_assinante(&mut self, chave: Chave, tag: String, r: Result<Option<(Operador, Cargos)>, String>) {
        let podem = self.assinantes(chave.0).to_vec();
        let nomes_podem = self.nomes_cargos(&podem);
        let Some(f) = self.formularios.get_mut(&chave) else { return };
        f.conferindo = false;
        let aviso = match r {
            Err(e) => format!("Não consegui identificar a tag: {e}"),
            Ok(None) => "Tag não registrada no RH.".into(),
            Ok(Some((o, _))) if !o.ativo => format!("{} está desligado(a) e não pode assinar.", o.nome),
            Ok(Some((o, c))) => {
                let dele: Vec<String> = c.da_pessoa(&o.cpf).iter().filter(|x| podem.contains(x)).map(|x| c.nome(x)).collect();
                if dele.is_empty() {
                    format!("{} não tem cargo para assinar (podem: {nomes_podem}).", o.nome)
                } else {
                    f.assinatura = Some(Assinatura {
                        tag,
                        nome: o.nome,
                        cargos: dele.join(", "),
                        em: chrono::Utc::now().to_rfc3339(),
                    });
                    f.assinando = false;
                    f.aviso = None;
                    return;
                }
            }
        };
        f.aviso = Some((true, aviso));
    }

    /// Busca os documentos (Checklist Setup e FIQI) já assinados das OPs na tela (só Injeção).
    fn carregar_setups(&self) -> Task<Message> {
        if self.tipo != Some(TipoTerminal::Injecao) {
            return Task::none();
        }
        let Some(p) = &self.painel else { return Task::none() };
        let ops: Vec<i64> = p.ops.iter().map(|o| o.codigo).collect();
        Task::batch(Doc::TODOS.map(|doc| {
            Task::perform(setup::listar_async(self.servidor.clone(), doc, ops.clone()), move |r| Message::Setups(doc, r))
        }))
    }

    /// Volumes verificados, palets e relação aberta do item `linha` da OP.
    fn extras_linha(&self, op: i64, linha: usize, l: &Linha) -> ExtrasLinha<'_> {
        ExtrasLinha {
            verificados: self.verificados(op, linha, l),
            palets: l.cod_produto.map(|c| self.palets_do_item(op, linha, c)).unwrap_or_default(),
            retiradas_aberto: self.retiradas_abertas.contains(&(op, linha)),
        }
    }

    /// Números dos volumes do item `linha` da OP já verificados pela Qualidade.
    fn verificados(&self, op: i64, linha: usize, l: &Linha) -> HashSet<usize> {
        self.setups
            .keys()
            .filter_map(|&(doc, o, _, v)| match v {
                Some(v) if doc == Doc::Qualidade && o == op && v.linha == linha && Some(v.cod_produto) == l.cod_produto => {
                    Some(v.n)
                }
                _ => None,
            })
            .collect()
    }

    /// Menu de ações do volume, aberto onde clicou (sem sair da janela).
    fn view_menu_volume(&self, op: i64, vol: Vol, onde: iced::Point) -> Element<'_, Message> {
        let achado = self.painel.as_ref().and_then(|p| p.ops.iter().find(|o| o.codigo == op)).and_then(|o| volume_da_op(o, vol));
        let mut col = column![].spacing(2);
        match achado {
            None => col = col.push(text("Esse volume não está mais na OP.").size(13).style(text::secondary)),
            Some((l, v)) => {
                col = col.push(
                    container(
                        column![
                            text(format!("Volume {} · {} pç", vol.n, producao::numero(v.quant, 3))).size(14).font(negrito()),
                            text(format!("OP {op} · {}", nome_item(l))).size(11).style(text::secondary),
                        ]
                        .spacing(2),
                    )
                    .padding([6, 12]),
                );
                col = col.push(iced::widget::rule::horizontal(1));
                // Verificação de qualidade: liberada nos volumes que a criticidade manda verificar.
                let chave = (Doc::Qualidade, op, 0, Some(vol));
                let verificado = self.setups.contains_key(&chave);
                let q = qualidade_volume(vol.n, l.volumes_previstos(), l.criticidade(), verificado);
                let (rotulo, dica, msg) = match q {
                    Qualidade::Verificado => {
                        let p = &self.setups[&chave];
                        (
                            "✔ Ver verificação de qualidade".to_string(),
                            format!("Verificado por {} · {}", p.assinado_nome, setup::data_hora(&p.concluido_em)),
                            Some(Message::AbrirSetup(chave)),
                        )
                    }
                    Qualidade::Verificar => {
                        let dica = match self.formularios.get(&chave) {
                            Some(f) if f.assinatura.is_some() => "Assinada · falta concluir",
                            Some(f) if f.faltam() < f.respostas.len() => "Em preenchimento",
                            _ => "CheckList Criticidade, FIQI e assinatura",
                        };
                        ("Verificação de qualidade".to_string(), dica.to_string(), Some(Message::AbrirSetup(chave)))
                    }
                    Qualidade::Dispensado => (
                        "Verificação de qualidade".to_string(),
                        match l.criticidade() {
                            Some(c) => format!("Não precisa neste volume (criticidade {c})"),
                            None => "Não precisa neste volume (sem criticidade: só 1º e último)".into(),
                        },
                        None,
                    ),
                };
                col = col.push(opcao_menu(rotulo, dica, msg));

                // Fechar palet: até este volume (se ele ainda está na máquina).
                let palets = self.palets_do_item(op, vol.linha, vol.cod_produto);
                let (dica, msg) = match palets.iter().find(|p| p.contem(vol.n)) {
                    Some(p) => (format!("Já retirado no palet dos volumes {} a {}", p.volume_inicio, p.volume_fim), None),
                    None => {
                        let inicio = palet::inicio_padrao(&palets, vol.n);
                        let k = vol.n + 1 - inicio;
                        (
                            format!("Volumes {inicio} a {} ({k} volume{})", vol.n, if k == 1 { "" } else { "s" }),
                            Some(Message::AbrirPalet(op, vol)),
                        )
                    }
                };
                col = col.push(opcao_menu("Fechar palet".into(), dica, msg));
            }
        }
        // Abre à direita e abaixo do clique; perto da borda, vai para dentro.
        let altura = 190.0;
        let x = onde.x.min(self.tela.width - LARGURA_MENU - 8.0).max(0.0);
        let y = onde.y.min(self.tela.height - altura - 8.0).max(0.0);
        let caixa = container(col).padding(4).width(LARGURA_MENU).style(|t: &Theme| {
            let p = t.extended_palette();
            container::Style {
                background: Some(Background::Color(p.background.base.color)),
                border: Border { color: p.background.strong.color, width: 1.0, radius: 6.0.into() },
                shadow: iced::Shadow {
                    color: iced::Color::from_rgba(0.0, 0.0, 0.0, 0.35),
                    offset: iced::Vector::new(2.0, 4.0),
                    blur_radius: 12.0,
                },
                ..container::Style::default()
            }
        });
        let fundo = container(opaque(caixa))
            .padding(iced::Padding { top: y, left: x, ..iced::Padding::ZERO })
            .width(Fill)
            .height(Fill);
        // Clicar fora (com qualquer botão) fecha, sem escurecer a tela.
        opaque(mouse_area(fundo).on_press(Message::FecharMenu).on_right_press(Message::FecharMenu))
    }

    /// Janela de fechar (alterar, apagar) um palet: a faixa de volumes e, no
    /// CONCLUIR, a tag de quem retira.
    fn view_form_palet<'a>(&'a self, f: &'a FormPalet) -> Element<'a, Message> {
        let n = producao::numero;
        let titulo = match f.modo {
            Modo::Fechar => "FECHAR PALET",
            Modo::Alterar(_) => "ALTERAR PALET",
            Modo::Apagar(_) => "APAGAR PALET",
        };
        let mut col = column![
            row![
                column![
                    text(format!("{titulo} · OP {}", f.op)).size(22).font(negrito()),
                    text(f.produto.as_str()).size(14).style(text::secondary),
                ]
                .spacing(2)
                .width(Fill),
                button(text("Fechar").size(13))
                    .padding([6, 14])
                    .style(button::secondary)
                    .on_press_maybe((!f.enviando).then_some(Message::FecharFormPalet)),
            ]
            .spacing(12)
            .align_y(Center),
        ]
        .spacing(14);

        let (total, quant) = self.faixa_palet(f);
        let k = f.fim.saturating_sub(f.inicio) + 1;
        let l = self.linha_da_op(f.op, f.linha);
        if let Modo::Apagar(_) = f.modo {
            col = col.push(
                text(format!(
                    "Apagar o palet dos volumes {} a {} ({k} volumes · {} pç)? Os volumes voltam a contar como em máquina.",
                    f.inicio,
                    f.fim,
                    n(quant, 3)
                ))
                .size(16),
            );
        } else {
            let opcoes: Vec<usize> = (1..=total).collect();
            let escolha = |rotulo: &'a str, valor: usize, msg: fn(usize) -> Message| {
                column![
                    text(rotulo).size(13).style(text::secondary),
                    pick_list(opcoes.clone(), Some(valor), msg).text_size(18).padding([6, 12]),
                ]
                .spacing(4)
            };
            col = col.push(
                row![escolha("Volume inicial", f.inicio, Message::PaletInicio), escolha("Volume final", f.fim, Message::PaletFim)]
                    .spacing(24),
            );
            if matches!(f.modo, Modo::Fechar) {
                col = col.push(
                    text("Padrão: do volume depois do último palet fechado (sem nenhum, do primeiro) até o volume escolhido.")
                        .size(12)
                        .style(text::secondary),
                );
            }
            col = col.push(text(format!("Retirar: {k} volume(s) · {} pç", n(quant, 3))).size(18).font(negrito()));
            // Como fica a máquina depois de retirar esta faixa.
            if let Some(l) = l {
                let antes = match f.modo {
                    Modo::Alterar(id) => self.palets.iter().find(|p| p.id == id),
                    _ => None,
                };
                let sai = |x: usize| (f.inicio..=f.fim).contains(&x) || (l.retirados.contains(&x) && !antes.is_some_and(|p| p.contem(x)));
                let (mut vols, mut pecas) = (0usize, 0.0);
                for (i, v) in l.volumes.iter().enumerate() {
                    if !sai(i + 1) {
                        vols += 1;
                        pecas += v.quant;
                    }
                }
                col = col.push(
                    text(format!("Em máquina depois: {vols} volume(s) · {} pç (de {total} lançados)", n(pecas, 3)))
                        .size(14)
                        .style(text::warning),
                );
            }
        }
        if let Some(p) = self.problema_palet(f) {
            col = col.push(text(p).size(14).style(text::danger));
        }

        // Rodapé: CONCLUIR pede a tag de quem retira.
        let acao: Element<'a, Message> = if f.enviando {
            text("Gravando no servidor...").size(15).style(text::secondary).into()
        } else if f.esperando_tag {
            let quem = match f.modo {
                Modo::Fechar => "do retirador",
                Modo::Alterar(_) => "de quem está alterando",
                Modo::Apagar(_) => "de quem está apagando",
            };
            let mut c = column![text(format!("Passe a tag (RFID) {quem} no leitor.")).size(18).font(negrito()).style(text::warning)]
                .spacing(4);
            if self.rfid.conectado == Some(false) {
                c = c.push(text("Leitor RFID não encontrado neste computador.").size(13).style(text::warning));
            }
            row![
                c.width(Fill),
                button(text("Cancelar").size(13)).padding([6, 14]).style(button::secondary).on_press(Message::PaletCancelarTag),
            ]
            .spacing(12)
            .align_y(Center)
            .into()
        } else {
            let (rotulo, estilo): (&str, EstiloBotao) = match f.modo {
                Modo::Apagar(_) => ("APAGAR", button::danger),
                _ => ("CONCLUIR", button::success),
            };
            button(text(rotulo).size(20).font(negrito()))
                .padding([12, 32])
                .style(estilo)
                .on_press_maybe(self.problema_palet(f).is_none().then_some(Message::PaletConcluir))
                .into()
        };
        col = col.push(container(acao).padding(12).width(Fill).style(container::bordered_box));
        if let Some(a) = &f.aviso {
            col = col.push(text(a.as_str()).size(14).style(text::danger));
        }
        col.into()
    }

    /// Busca os palets fechados das OPs na tela.
    fn carregar_palets(&self) -> Task<Message> {
        let Some(p) = &self.painel else { return Task::none() };
        let ops: Vec<i64> = p.ops.iter().map(|o| o.codigo).collect();
        Task::perform(palet::listar_async(self.servidor.clone(), ops), Message::Palets)
    }

    /// Marca em cada item os volumes que saíram em palets.
    fn aplicar_palets(&mut self) {
        let Some(p) = &mut self.painel else { return };
        for op in &mut p.ops {
            for (i, l) in op.itens.iter_mut().enumerate() {
                let Some(cod) = l.cod_produto else { continue };
                let doitem: Vec<&Palet> = self.palets.iter().filter(|x| x.do_item(op.codigo, i, cod)).collect();
                l.retirados = (1..=l.volumes.len()).filter(|n| doitem.iter().any(|x| x.contem(*n))).collect();
            }
        }
    }

    /// Palets do item (OP, posição, produto), do primeiro volume ao último.
    fn palets_do_item(&self, op: i64, linha: usize, cod_produto: i64) -> Vec<&Palet> {
        let mut l: Vec<&Palet> = self.palets.iter().filter(|p| p.do_item(op, linha, cod_produto)).collect();
        l.sort_by_key(|p| p.volume_inicio);
        l
    }

    fn linha_da_op(&self, op: i64, linha: usize) -> Option<&Linha> {
        self.painel.as_ref()?.ops.iter().find(|o| o.codigo == op)?.itens.get(linha)
    }

    /// "Fechar palet" no volume `vol`: do volume depois do último fechado até ele.
    fn abrir_palet(&mut self, op: i64, vol: Vol) {
        let Some(l) = self.linha_da_op(op, vol.linha).filter(|l| l.cod_produto == Some(vol.cod_produto)) else { return };
        let produto = nome_item(l);
        let inicio = palet::inicio_padrao(&self.palets_do_item(op, vol.linha, vol.cod_produto), vol.n);
        self.status_palet = None;
        self.form_palet = Some(FormPalet {
            op,
            linha: vol.linha,
            cod_produto: vol.cod_produto,
            produto,
            modo: Modo::Fechar,
            inicio: inicio.min(vol.n),
            fim: vol.n,
            esperando_tag: false,
            enviando: false,
            aviso: None,
        });
    }

    /// Alterar (ou apagar) o palet `id`.
    fn abrir_palet_existente(&mut self, id: i64, apagar: bool) {
        let Some(p) = self.palets.iter().find(|p| p.id == id) else { return };
        let produto = self.linha_da_op(p.op, p.linha).map(nome_item).unwrap_or_default();
        self.status_palet = None;
        self.form_palet = Some(FormPalet {
            op: p.op,
            linha: p.linha,
            cod_produto: p.cod_produto,
            produto,
            modo: if apagar { Modo::Apagar(id) } else { Modo::Alterar(id) },
            inicio: p.volume_inicio,
            fim: p.volume_fim,
            esperando_tag: false,
            enviando: false,
            aviso: None,
        });
    }

    /// Volumes lançados do item do palet e as peças da faixa.
    fn faixa_palet(&self, f: &FormPalet) -> (usize, f64) {
        let Some(l) = self.linha_da_op(f.op, f.linha) else { return (0, 0.0) };
        let quant = l.volumes.iter().enumerate().filter(|(i, _)| (f.inicio..=f.fim).contains(&(i + 1))).map(|(_, v)| v.quant).sum();
        (l.volumes.len(), quant)
    }

    /// O que impede concluir (`None` = pode).
    fn problema_palet(&self, f: &FormPalet) -> Option<String> {
        if let Modo::Apagar(_) = f.modo {
            return None;
        }
        let (total, _) = self.faixa_palet(f);
        if f.inicio < 1 || f.fim < f.inicio {
            return Some("Escolha o volume inicial e o final.".into());
        }
        if f.fim > total {
            return Some(format!("O item tem {total} volumes lançados: o final não pode passar disso."));
        }
        let fora = match f.modo {
            Modo::Alterar(id) => Some(id),
            _ => None,
        };
        palet::conflito(&self.palets_do_item(f.op, f.linha, f.cod_produto), f.inicio, f.fim, fora).map(|p| {
            format!(
                "Os volumes {} a {} já foram retirados em outro palet: um volume não pode ser retirado duas vezes.",
                p.volume_inicio, p.volume_fim
            )
        })
    }

    /// Passaram a tag com o palet esperando quem retira: grava no servidor.
    fn tag_palet(&mut self, tag: String) -> Task<Message> {
        let operador = operador::ativo(&self.turnos).map(|t| (t.nome.clone(), t.cpf.clone()));
        let Some(f) = &self.form_palet else { return Task::none() };
        if f.enviando {
            return Task::none();
        }
        let (_, quant) = self.faixa_palet(f);
        let pedido = f.pedido(&tag, quant, self.injetora.as_deref(), operador.as_ref().map(|(n, c)| (n.as_str(), c.as_str())));
        let raiz = self.servidor.clone();
        if let Some(f) = &mut self.form_palet {
            f.enviando = true;
            f.aviso = None;
        }
        Task::perform(palet::enviar_async(raiz, pedido), Message::PaletEnviado)
    }

    /// Busca quem já assinou a instrução de operação das OPs na tela (só Injeção).
    fn carregar_lidas(&self) -> Task<Message> {
        if self.tipo != Some(TipoTerminal::Injecao) {
            return Task::none();
        }
        let Some(p) = &self.painel else { return Task::none() };
        let ops: Vec<i64> = p.ops.iter().map(|o| o.codigo).collect();
        Task::perform(instrucao::listar_async(self.servidor.clone(), ops), Message::InstrucoesLidas)
    }

    /// OPs na tela com FIQI cuja instrução o operador ativo ainda não assinou
    /// (`None` = não há, ou ainda não se sabe).
    fn leitura_pendente(&self) -> Option<Leitura> {
        if self.tipo != Some(TipoTerminal::Injecao) || !self.instrucoes_lidas_ok {
            return None;
        }
        let t = operador::ativo(&self.turnos)?;
        let cpf = instrucao::so_digitos(&t.cpf);
        let ops: Vec<(i64, Vec<(i64, i64)>)> = self
            .painel
            .as_ref()?
            .ops
            .iter()
            .filter(|o| !self.instrucoes_lidas.contains(&(o.codigo, cpf.clone())))
            .map(|o| (o.codigo, fiqis_da_op(o).iter().filter(|f| f.encontrada).map(|f| (f.id, f.versao)).collect::<Vec<_>>()))
            .filter(|(_, fiqis)| !fiqis.is_empty())
            .collect();
        (!ops.is_empty() && !cpf.is_empty()).then(|| Leitura {
            nome: t.nome.clone(),
            cpf,
            ops,
            assinando: false,
            enviando: false,
            aviso: None,
        })
    }

    /// Abre o popup da instrução (se houver o que assinar) e busca as fotos.
    fn abrir_leitura(&mut self) -> Task<Message> {
        self.leitura = self.leitura_pendente();
        if self.leitura.is_some() { self.carregar_anexos() } else { Task::none() }
    }

    /// Passaram a tag com o popup esperando a assinatura do operador: o servidor
    /// confere que a tag é do próprio operador e grava.
    fn tag_leitura(&mut self, tag: String) -> Task<Message> {
        let injetora = self.injetora.clone();
        let Some(l) = &mut self.leitura else { return Task::none() };
        if l.enviando {
            return Task::none();
        }
        l.enviando = true;
        l.aviso = None;
        let corpo = l.corpo(&tag, injetora.as_deref());
        Task::perform(instrucao::assinar_async(self.servidor.clone(), corpo), Message::LeituraAssinada)
    }

    /// Abre o documento: o já assinado (só ver) ou o preenchimento.
    fn abrir_setup(&mut self, chave: Chave) -> Task<Message> {
        let (doc, op, id, vol) = chave;
        self.setup_aberto = Some(chave);
        self.status_setup = None;
        let carregar_cargos = !matches!(self.cargos, Some(Ok(_)));
        if !self.setups.contains_key(&chave) {
            let atual = self.painel.as_ref().and_then(|p| p.ops.iter().find(|o| o.codigo == op)).and_then(|o| {
                conteudo_da_op(o, doc, id, vol)
            });
            match (atual, self.formularios.get_mut(&chave)) {
                // A Qualidade mudou o documento: começa de novo com o novo.
                (Some(c), Some(f)) if f.mudou_na_qualidade(&c) => {
                    *f = Formulario::novo(op, c);
                    f.aviso = Some((true, "Foi alterado pela Qualidade: confira e assine de novo.".into()));
                }
                (Some(c), None) => {
                    self.formularios.insert(chave, Formulario::novo(op, c));
                }
                _ => {}
            }
        }
        let cargos = if carregar_cargos { self.carregar_cargos() } else { Task::none() };
        // A FIQI mostra as fotos: busca as que ainda não estão na memória.
        if doc == Doc::Setup { cargos } else { Task::batch([cargos, self.carregar_anexos()]) }
    }

    fn carregar_cargos(&self) -> Task<Message> {
        Task::perform(permissoes::cargos_async(self.servidor.clone()), Message::Cargos)
    }

    fn carregar_permissoes(&self) -> Task<Message> {
        Task::perform(permissoes::carregar_async(self.servidor.clone()), Message::PermissoesCarregadas)
    }

    fn usa_balanca(&self) -> bool {
        self.tipo != Some(TipoTerminal::Injecao)
    }

    fn tema(&self) -> Theme {
        if self.escuro { Theme::GruvboxDark } else { Theme::GruvboxLight }
    }

    fn update(&mut self, msg: Message) -> Task<Message> {
        // Escolheu uma ação do menu do volume: o menu fecha (mesmo se pedir a tag).
        if matches!(msg, Message::AbrirSetup(_) | Message::AbrirPalet(..)) {
            self.menu = None;
        }
        // Botão com regra de permissão: só depois da tag de quem pode.
        let Some(msg) = self.pedir_permissao(msg) else { return Task::none() };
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
                // Os cargos servem para mostrar os nomes nos pedidos de tag.
                return Task::batch([self.carregar_permissoes(), self.carregar_cargos()]);
            }
            Message::Conexao(Estado::Permissoes) => return self.carregar_permissoes(),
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
                        let setups = self.carregar_setups();
                        // As fotos das FIQIs ficam na tela inicial (ao lado de cada item): busca as que faltam.
                        self.aplicar_palets();
                        let lidas = self.carregar_lidas();
                        let palets = self.carregar_palets();
                        return Task::batch([setups, lidas, palets, self.carregar_anexos()]);
                    }
                    // Mantém o que já estava na tela; só avisa.
                    Err(e) => self.erro_producao = Some(e),
                }
            }
            Message::Producao(..) => {}
            Message::Rfid(evento) => {
                let usa_balanca = self.usa_balanca();
                let assinando = self.esperando_assinatura();
                let lendo = self.leitura.as_ref().is_some_and(|l| l.assinando);
                let paletando = self.form_palet.as_ref().is_some_and(|f| f.esperando_tag);
                let r = &mut self.rfid;
                match evento {
                    rfid::Evento::Leitor(c) => {
                        r.conectado = Some(c);
                        r.erro = None;
                    }
                    rfid::Evento::Erro(e) => r.erro = Some(e),
                    // Um botão está esperando a tag: ela é só para liberar (não troca o operador).
                    rfid::Evento::Tag(tag) if self.pedido_perm.is_some() => return self.tag_permissao(tag),
                    // A Checklist Setup está esperando a assinatura (também não troca o operador).
                    rfid::Evento::Tag(tag) if assinando.is_some() => {
                        return self.tag_assinatura(assinando.expect("conferido"), tag);
                    }
                    // Quem retira o palet se identificando (não troca o operador).
                    rfid::Evento::Tag(tag) if paletando => return self.tag_palet(tag),
                    // O operador assinando que leu a instrução de operação (não troca o operador).
                    rfid::Evento::Tag(tag) if lendo => return self.tag_leitura(tag),
                    // Fora da Injeção o leitor só serve para liberar botões.
                    rfid::Evento::Tag(_) if usa_balanca => {}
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
                let mut trocou = false;
                if let Some(l) = self.rfid.tags.iter_mut().find(|l| l.n == n) {
                    if let Ok(Some(o)) = &d
                        && operador::registrar(&mut self.turnos, o, l.em)
                    {
                        trocou = true;
                        self.erro_turnos =
                            operador::salvar_turnos(&self.turnos).err().map(|e| format!("Histórico não salvo: {e:#}"));
                    }
                    l.dono = match d {
                        Ok(Some(o)) => Dono::Achado(o),
                        Ok(None) => Dono::NaoRegistrada,
                        Err(e) => Dono::Erro(e),
                    };
                }
                // Novo operador: mostra a instrução das OPs em que ele ainda não trabalhou
                // (confere no servidor antes, pode ter assinado em outro terminal).
                if trocou {
                    self.leitura = None;
                    self.abrir_leitura = true;
                    return self.carregar_lidas();
                }
            }
            Message::InstrucoesLidas(Ok(lidas)) => {
                self.instrucoes_lidas = lidas;
                self.instrucoes_lidas_ok = true;
                if std::mem::take(&mut self.abrir_leitura) {
                    return self.abrir_leitura();
                }
                // Assinou em outro terminal (ou as OPs mudaram): fecha se não há mais o que assinar.
                if self.leitura.as_ref().is_some_and(|l| !l.enviando) && self.leitura_pendente().is_none() {
                    self.leitura = None;
                }
            }
            // Sem saber o que já foi assinado, o popup espera a próxima busca.
            Message::InstrucoesLidas(Err(_)) => {}
            Message::AbrirLeitura => return self.abrir_leitura(),
            Message::FecharLeitura => {
                if !self.leitura.as_ref().is_some_and(|l| l.enviando) {
                    self.leitura = None;
                }
            }
            Message::LeituraAssinar => {
                if let Some(l) = &mut self.leitura {
                    l.assinando = true;
                    l.aviso = None;
                }
            }
            Message::LeituraCancelar => {
                if let Some(l) = self.leitura.as_mut().filter(|l| !l.enviando) {
                    l.assinando = false;
                    l.aviso = None;
                }
            }
            Message::LeituraAssinada(Ok(lidas)) => {
                self.instrucoes_lidas.extend(lidas);
                self.leitura = None;
            }
            // Continua esperando a tag (ex.: passou a tag de outra pessoa).
            Message::LeituraAssinada(Err(e)) => {
                if let Some(l) = &mut self.leitura {
                    l.enviando = false;
                    l.aviso = Some(e);
                }
            }
            Message::MenuVolume(op, vol) => self.menu = Some((op, vol, self.cursor)),
            Message::FecharMenu => self.menu = None,
            Message::Cursor(p) => self.cursor = p,
            Message::Toque(p) => {
                // O toque pode chegar depois do clique na linha: o menu que acabou de abrir vai para onde tocou.
                if let Some(m) = self.menu.as_mut().filter(|m| m.2 == self.cursor) {
                    m.2 = p;
                }
                self.cursor = p;
            }
            Message::Tela(t) => self.tela = t,
            Message::Palets(Ok(lista)) => {
                self.palets = lista;
                self.aplicar_palets();
            }
            Message::Palets(Err(e)) => self.status_palet = Some((true, format!("Não consegui buscar os palets fechados: {e}"))),
            Message::AbrirPalet(op, vol) => self.abrir_palet(op, vol),
            Message::AlternarRetiradas(op, i) => {
                if !self.retiradas_abertas.remove(&(op, i)) {
                    self.retiradas_abertas.insert((op, i));
                }
            }
            Message::AlterarPalet(id) => self.abrir_palet_existente(id, false),
            Message::ApagarPalet(id) => self.abrir_palet_existente(id, true),
            Message::PaletInicio(n) => {
                if let Some(f) = self.form_palet.as_mut().filter(|f| !f.enviando) {
                    f.inicio = n;
                    f.fim = f.fim.max(n);
                    f.esperando_tag = false;
                    f.aviso = None;
                }
            }
            Message::PaletFim(n) => {
                if let Some(f) = self.form_palet.as_mut().filter(|f| !f.enviando) {
                    f.fim = n;
                    f.inicio = f.inicio.min(n);
                    f.esperando_tag = false;
                    f.aviso = None;
                }
            }
            Message::PaletConcluir => {
                let erro = self.form_palet.as_ref().and_then(|f| self.problema_palet(f));
                if let Some(f) = self.form_palet.as_mut().filter(|f| !f.enviando) {
                    match erro {
                        Some(e) => f.aviso = Some(e),
                        None => {
                            f.esperando_tag = true;
                            f.aviso = None;
                        }
                    }
                }
            }
            Message::PaletCancelarTag => {
                if let Some(f) = self.form_palet.as_mut().filter(|f| !f.enviando) {
                    f.esperando_tag = false;
                }
            }
            Message::FecharFormPalet => {
                if !self.form_palet.as_ref().is_some_and(|f| f.enviando) {
                    self.form_palet = None;
                }
            }
            Message::PaletEnviado(Ok(())) => {
                if let Some(f) = self.form_palet.take() {
                    let feito = match f.modo {
                        Modo::Fechar => format!("Palet fechado: volumes {} a {}.", f.inicio, f.fim),
                        Modo::Alterar(_) => format!("Palet alterado: volumes {} a {}.", f.inicio, f.fim),
                        Modo::Apagar(_) => "Palet apagado: os volumes voltaram para em máquina.".to_string(),
                    };
                    self.status_palet = Some((false, feito));
                }
                return self.carregar_palets();
            }
            // Corrige a faixa (ou passa a tag de novo) e conclui outra vez.
            Message::PaletEnviado(Err(e)) => {
                if let Some(f) = &mut self.form_palet {
                    f.enviando = false;
                    f.esperando_tag = false;
                    f.aviso = Some(e);
                }
                return self.carregar_palets();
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
            Message::CfgAba(a) => {
                self.cfg_aba = a;
                // Os cargos do RH são buscados ao abrir a aba (podem ter mudado).
                if a == CfgAba::Permissoes && self.desbloqueado {
                    self.cargos = None;
                    return Task::batch([self.carregar_permissoes(), self.carregar_cargos()]);
                }
            }
            Message::PermissoesCarregadas(Ok(d)) => {
                self.erro_permissoes = None;
                let antes = self.permissoes.as_ref().map(|d| d.dados.clone()).unwrap_or_default();
                // Sem mudança por fazer, a edição acompanha o servidor.
                if self.perm_edicao == antes {
                    self.perm_edicao = d.dados.clone();
                } else if antes != d.dados {
                    self.status_perm = Some((
                        true,
                        "As permissões foram alteradas em outro terminal; descarte para ver as novas.".into(),
                    ));
                }
                self.permissoes = Some(d);
            }
            Message::PermissoesCarregadas(Err(e)) => self.erro_permissoes = Some(e),
            Message::Cargos(r) => self.cargos = Some(r),
            // Daqui para baixo só com as Configurações desbloqueadas.
            _ if !self.desbloqueado
                && matches!(
                    msg,
                    Message::PermCargo(..) | Message::PermAssinante(..) | Message::PermSalvar | Message::PermDescartar
                ) => {}
            Message::PermCargo(b, cargo) => self.perm_edicao.alternar(b, &cargo),
            Message::PermAssinante(doc, cargo) => self.perm_edicao.alternar_assinante(doc.regra(), &cargo),
            Message::PermDescartar => {
                self.perm_edicao = self.permissoes.as_ref().map(|d| d.dados.clone()).unwrap_or_default();
                self.status_perm = None;
                return self.carregar_permissoes();
            }
            Message::PermSalvar => {
                let Some(senha) = self.senha_cfg.clone() else {
                    self.status_perm = Some((true, "Bloqueie e entre de novo com a senha para salvar.".into()));
                    return Task::none();
                };
                if self.salvando_perm {
                    return Task::none();
                }
                self.salvando_perm = true;
                self.status_perm = None;
                let versao = self.permissoes.as_ref().map_or(0, |d| d.versao);
                return Task::perform(
                    permissoes::gravar_async(self.servidor.clone(), senha, versao, self.perm_edicao.clone()),
                    Message::PermSalva,
                );
            }
            Message::PermSalva(r) => {
                self.salvando_perm = false;
                match r {
                    Ok(d) => {
                        self.perm_edicao = d.dados.clone();
                        self.permissoes = Some(d);
                        self.status_perm = Some((false, "Permissões salvas (valem em todos os terminais).".into()));
                    }
                    Err(e) => self.status_perm = Some((true, format!("Não salvei: {e}"))),
                }
            }
            Message::PermissaoTag(r) => return self.conferir_permissao(r),
            Message::CancelarPermissao => self.pedido_perm = None,
            Message::AbrirSetup(chave) => return self.abrir_setup(chave),
            Message::FecharSetup => {
                // O preenchimento fica guardado; só para de esperar a tag.
                if let Some(f) = self.setup_aberto.take().and_then(|c| self.formularios.get_mut(&c)) {
                    f.assinando = false;
                }
                self.status_setup = None;
            }
            Message::Setups(doc, Ok(s)) => {
                self.setups_lidos.insert(doc);
                self.erro_setups.remove(&doc);
                // Assinado (talvez em outro terminal): o rascunho daqui não serve mais.
                self.formularios.retain(|c, _| !s.contains_key(c));
                self.setups.retain(|c, _| c.0 != doc);
                self.setups.extend(s);
            }
            Message::Setups(doc, Err(e)) => {
                self.erro_setups.insert(doc, e);
            }
            Message::SetupResposta(item, resposta) => {
                if let Some(f) = self.setup_aberto.and_then(|c| self.formularios.get_mut(&c)) {
                    f.responder(item, resposta);
                }
            }
            Message::SetupObs(texto) => {
                if let Some(f) = self.setup_aberto.and_then(|c| self.formularios.get_mut(&c)) {
                    f.observar(texto);
                }
            }
            Message::SetupAssinar => {
                let pode = self.setup_aberto.is_some_and(|c| !self.assinantes(c.0).is_empty());
                if let Some(f) = self.setup_aberto.and_then(|c| self.formularios.get_mut(&c))
                    && pode
                    && f.faltam() == 0
                {
                    // "Trocar assinatura": a anterior sai.
                    f.assinatura = None;
                    f.assinando = true;
                    f.aviso = None;
                }
            }
            Message::SetupCancelarAssinatura => {
                if let Some(f) = self.setup_aberto.and_then(|c| self.formularios.get_mut(&c)) {
                    f.assinando = false;
                }
            }
            Message::SetupAssinante(chave, tag, r) => self.conferir_assinante(chave, tag, r),
            Message::SetupConcluir => {
                let Some(chave) = self.setup_aberto else { return Task::none() };
                let operador = operador::ativo(&self.turnos).map(|t| (t.nome.clone(), t.cpf.clone()));
                let injetora = self.injetora.clone();
                let Some(f) = self.formularios.get_mut(&chave) else { return Task::none() };
                if !f.pode_concluir() {
                    return Task::none();
                }
                let Some(corpo) = f.corpo(injetora.as_deref(), operador.as_ref().map(|(n, c)| (n.as_str(), c.as_str())))
                else {
                    return Task::none();
                };
                f.salvando = true;
                f.aviso = None;
                return Task::perform(setup::concluir_async(self.servidor.clone(), chave.0, corpo), move |r| {
                    Message::SetupConcluida(chave, r)
                });
            }
            Message::SetupConcluida(chave, Ok(p)) => {
                self.formularios.remove(&chave);
                self.setups.insert(chave, p);
                if self.setup_aberto == Some(chave) {
                    self.status_setup = Some(format!("{} assinada e salva no servidor.", chave.0.titulo()));
                }
            }
            Message::SetupConcluida(chave, Err(e)) => {
                if let Some(f) = self.formularios.get_mut(&chave) {
                    f.salvando = false;
                    f.aviso = Some((true, format!("Não salvei: {e}")));
                }
                // Talvez outro terminal tenha concluído antes: confere.
                return self.carregar_setups();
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
                let digitada = std::mem::take(&mut self.senha);
                match r {
                    Ok(true) => {
                        self.desbloqueado = true;
                        self.erro_senha = None;
                        self.senha_cfg = Some(digitada);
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
        self.senha_cfg = None;
        self.cfg_aba = CfgAba::Geral;
        self.status_perm = None;
        // Edição não salva é descartada.
        self.perm_edicao = self.permissoes.as_ref().map(|d| d.dados.clone()).unwrap_or_default();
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
        // Antes da foto ampliada: clicar numa foto da instrução abre por cima.
        if let Some(l) = &self.leitura {
            let p = painel(self.view_leitura(l)).width(Fill).height(Fill).max_width(1400);
            camadas.push(camada(p, Posicao::Cheia, Message::FecharLeitura));
        }
        if let Some(c) = &self.checklist_aberta {
            camadas.push(camada(painel(view_checklist(c)).width(760).max_height(760), Posicao::Centro, Message::FecharChecklist));
        }
        if let Some(a) = &self.imagem_aberta {
            camadas.push(camada(painel(self.view_imagem(a)).width(Fill).height(Fill), Posicao::Cheia, Message::FecharImagem));
        }
        if let Some((op, vol, onde)) = self.menu {
            camadas.push(self.view_menu_volume(op, vol, onde));
        }
        if let Some(f) = &self.form_palet {
            camadas.push(camada(painel(self.view_form_palet(f)).width(680), Posicao::Centro, Message::FecharFormPalet));
        }
        if let Some(chave) = self.setup_aberto {
            let p = painel(self.view_setup(chave)).width(Fill).height(Fill).max_width(1100);
            camadas.push(camada(p, Posicao::Cheia, Message::FecharSetup));
        }
        if let Some(p) = &self.pedido_perm {
            camadas.push(camada(painel(self.view_pedido_permissao(p)).width(520), Posicao::Centro, Message::CancelarPermissao));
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
        let operador = button(conteudo).padding([4, 16]).style(estilo_botao).on_press(Message::AlternarHistorico);
        // Fechou o popup sem assinar: lembra aqui até assinar.
        let pendente = (self.leitura.is_none() && self.leitura_pendente().is_some()).then(|| {
            button(text("ASSINAR INSTRUÇÃO").size(13).font(negrito()))
                .padding([8, 12])
                .style(button::danger)
                .on_press(Message::AbrirLeitura)
        });
        Some(row![operador].push(pendente).spacing(8).align_y(Center).into())
    }

    /// Popup para o operador que entrou numa OP em que ainda não trabalhou: a
    /// instrução de operação e as fotos das FIQIs de cada OP e, no final, a
    /// assinatura com a tag dele.
    fn view_leitura<'a>(&'a self, l: &'a Leitura) -> Element<'a, Message> {
        let topo = row![
            column![
                text("Instrução de operação").size(22).font(negrito()),
                text(format!(
                    "Operador: {}. Leia a instrução de operação e veja as fotos de cada OP; no final, assine.",
                    l.nome.to_uppercase()
                ))
                .size(14)
                .style(text::secondary),
            ]
            .spacing(4)
            .width(Fill),
            button(text("Assinar depois").size(13))
                .padding([6, 14])
                .style(button::secondary)
                .on_press_maybe((!l.enviando).then_some(Message::FecharLeitura)),
        ]
        .spacing(12)
        .align_y(Center);

        let mut corpo = column![].spacing(16).padding(iced::Padding { right: 12.0, ..iced::Padding::ZERO });
        let ops = self.painel.as_ref().map(|p| p.ops.as_slice()).unwrap_or_default();
        for (codigo, _) in &l.ops {
            let Some(op) = ops.iter().find(|o| o.codigo == *codigo) else { continue };
            let linhas: Vec<&Linha> = op.itens.iter().collect();
            corpo = corpo.push(
                column![text(format!("OP {codigo}")).size(18).font(negrito()), self.view_fiqi_operador(&linhas)].spacing(6),
            );
        }

        // No final de tudo: a declaração e a assinatura.
        let acao: Element<'a, Message> = if l.enviando {
            text("Gravando a assinatura...").size(15).style(text::secondary).into()
        } else if l.assinando {
            row![
                text(format!("Passe a tag (RFID) de {} no leitor para assinar.", l.nome)).size(16).font(negrito()).style(text::warning),
                button(text("Cancelar").size(13)).padding([6, 14]).style(button::secondary).on_press(Message::LeituraCancelar),
            ]
            .spacing(12)
            .align_y(Center)
            .into()
        } else {
            button(text("Assinar").size(18).font(negrito()))
                .padding([10, 32])
                .style(button::success)
                .on_press(Message::LeituraAssinar)
                .into()
        };
        let mut fim = column![text("Concordo E Assino que Li A instrução de Operação e Fotos").size(18).font(negrito()), acao]
            .spacing(10)
            .align_x(Center)
            .width(Fill);
        if let Some(a) = &l.aviso {
            fim = fim.push(text(a.as_str()).size(14).style(text::danger));
        }
        corpo = corpo.push(container(fim).padding(16).width(Fill).style(container::bordered_box));

        column![topo, scrollable(corpo).spacing(8).height(Fill)].spacing(14).into()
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

    fn view_painel<'a>(&'a self, p: &'a Painel) -> Column<'a, Message> {
        let mut col = column![].spacing(14);
        // Resultado do último palet fechado/alterado/apagado.
        if let Some((erro, msg)) = &self.status_palet {
            let estilo: EstiloTexto = if *erro { text::danger } else { text::success };
            col = col.push(text(msg.as_str()).size(15).font(negrito()).style(estilo));
        }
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
            let injecao = self.tipo == Some(TipoTerminal::Injecao);
            let mut c = column![titulo].spacing(12);
            // Na Injeção os títulos dos cartões já estão no cabeçalho da produção.
            if !injecao {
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
                c = c.push(view_linha(l, por_item, (op.codigo, i), aberto, self.grade_volumes, self.janela_volumes.get(&(op.codigo, i)).copied().unwrap_or(0), self.extras_linha(op.codigo, i, l)));
            }
            // Na Injeção, à direita: CHECKLIST SETUP, CHECKLIST CRITICIDADE (só ver) e FIQI lado a lado e, colada
            // embaixo, a instrução de operação e as fotos da FIQI (para o operador).
            let bloco: Element<'a, Message> = if injecao {
                let direita = column![
                    row![self.botao_criticidade(op), self.botoes_doc(op, Doc::Setup), self.botoes_doc(op, Doc::Fiqi)].spacing(6),
                    self.view_fiqi_operador(&linhas),
                ]
                .spacing(4)
                .width(FillPortion(1));
                row![c.width(FillPortion(1)), direita].spacing(20).into()
            } else {
                c.into()
            };
            col = col.push(container(bloco).padding(14).width(Fill).style(container::bordered_box));
        }
        for aviso in &p.avisos {
            col = col.push(text(aviso.as_str()).size(13).style(text::warning));
        }
        col
    }

    /// Botão grande do documento da OP (CHECKLIST SETUP ou FIQI; um por
    /// documento, se os produtos tiverem documentos diferentes): verde =
    /// assinado, vermelho = falta, cinza = nenhum associado nos Dados P/ OP.
    fn botoes_doc<'a>(&'a self, op: &'a OpMaquina, doc: Doc) -> Element<'a, Message> {
        let grande = |sub: String, estilo: EstiloBotao, msg: Option<Message>| -> Element<'a, Message> {
            botao_da_op(doc.titulo(), sub, estilo, msg)
        };
        let lista = docs_da_op(op, doc);
        if lista.is_empty() {
            let sub = match doc {
                Doc::Setup => "Sem checklist associada",
                Doc::Fiqi | Doc::Qualidade => "Sem FIQI associada",
            };
            return grande(sub.into(), button::secondary, None);
        }
        let varias = lista.len() > 1;
        let botoes = lista.into_iter().map(|(id, nome)| {
            let chave = (doc, op.codigo, id, None);
            let nome = if varias { format!("{nome} · ") } else { String::new() };
            let msg = Some(Message::AbrirSetup(chave));
            if let Some(p) = self.setups.get(&chave) {
                let sub = format!("{nome}Assinada · {} · {}", p.assinado_nome, setup::data_hora(&p.concluido_em));
                return grande(sub, button::success, msg);
            }
            let situacao = match self.formularios.get(&chave) {
                _ if !self.setups_lidos.contains(&doc) && self.erro_setups.contains_key(&doc) => {
                    "Não consegui conferir no servidor"
                }
                Some(f) if f.assinatura.is_some() => "Assinada · falta concluir",
                Some(f) if f.faltam() < f.respostas.len() => "Em preenchimento",
                _ if doc == Doc::Fiqi => "Falta assinar",
                _ => "Não preenchida",
            };
            grande(format!("{nome}{situacao}"), button::danger, msg)
        });
        Column::with_children(botoes).spacing(6).width(Fill).into()
    }

    /// Botão CHECKLIST CRITICIDADE da OP (cinza, só para ver a checklist; um por
    /// checklist, se os produtos tiverem checklists diferentes).
    fn botao_criticidade<'a>(&'a self, op: &'a OpMaquina) -> Element<'a, Message> {
        let botao = |sub: String, msg: Option<Message>| -> Element<'a, Message> {
            botao_da_op("CHECKLIST CRITICIDADE", sub, button::secondary, msg)
        };
        let mut lista: Vec<&Checklist> = Vec::new();
        for l in &op.itens {
            if let SituacaoDadosOp::Cadastrado(d) = &l.dados_op
                && let Some(c) = &d.checklist_criticidade
                && !lista.iter().any(|x| x.id == c.id)
            {
                lista.push(c);
            }
        }
        if lista.is_empty() {
            return botao("Sem checklist associada".into(), None);
        }
        let botoes = lista.into_iter().map(|c| {
            let sub = if c.encontrada { format!("{} · ver", c.nome) } else { format!("{} (não veio do servidor)", c.nome) };
            botao(sub, Some(Message::AbrirChecklist(c.clone())))
        });
        Column::with_children(botoes).spacing(6).width(Fill).into()
    }

    /// Documento aberto: o já assinado (só ver) ou o preenchimento.
    fn view_setup(&self, chave: Chave) -> Element<'_, Message> {
        let (doc, op, _, _) = chave;
        let cabecalho = |nome: &str| {
            row![
                column![
                    text(format!("{} · OP {op}", doc.titulo())).size(24).font(negrito()),
                    text(nome.to_string()).size(16).style(text::secondary),
                ]
                .spacing(2),
                space::horizontal(),
                button(text("Fechar").size(14)).padding([6, 16]).style(button::secondary).on_press(Message::FecharSetup),
            ]
            .align_y(Center)
        };
        if let Some(p) = self.setups.get(&chave) {
            let nome = match (p.vol, p.volume_quant) {
                (Some(v), Some(q)) => format!("Volume {} · {} pç · {}", v.n, producao::numero(q, 3), p.nome),
                (Some(v), None) => format!("Volume {} · {}", v.n, p.nome),
                (None, _) => p.nome.clone(),
            };
            return self.view_setup_concluida(chave, p, cabecalho(&nome));
        }
        let Some(f) = self.formularios.get(&chave) else {
            return column![
                cabecalho(""),
                text("Esse documento não está mais nos Dados P/ OP dos produtos desta OP. Atualize a produção.")
                    .size(15)
                    .style(text::warning),
            ]
            .spacing(16)
            .into();
        };

        // O que se confere: os itens da checklist ou a FIQI inteira.
        let (topo, corpo): (Column<'_, Message>, Column<'_, Message>) = match &f.conteudo {
            Conteudo::Setup(c) => {
                let mut topo = column![cabecalho(&c.nome)].spacing(8);
                if !c.encontrada {
                    topo = topo.push(
                        text("Essa checklist não veio do servidor (foi excluída?). Atualize a produção.")
                            .size(15)
                            .style(text::danger),
                    );
                    return topo.into();
                }
                if !c.descricao.is_empty() {
                    topo = topo.push(text(c.descricao.as_str()).size(14));
                }
                topo = topo.push(text(versao(c.versao, &c.atualizado_em, &c.atualizado_por)).size(12).style(text::secondary));
                (topo, view_itens(c, &f.respostas))
            }
            Conteudo::Qualidade { vol, quant, produto, checklist, fiqi } => {
                let mut topo = column![cabecalho(&format!(
                    "{produto} · Volume {} · {} pç",
                    vol.n,
                    producao::numero(*quant, 3)
                ))]
                .spacing(8);
                topo = topo.push(
                    text("Responda a CheckList Criticidade e confira a FIQI. Com tudo respondido, assine e conclua.")
                        .size(14)
                        .style(text::secondary),
                );
                let mut corpo = column![].spacing(12);
                match checklist {
                    Some(c) if c.encontrada => {
                        corpo = corpo
                            .push(text(format!("CheckList Criticidade: {}", c.nome)).size(18).font(negrito()))
                            .push(text(versao(c.versao, &c.atualizado_em, &c.atualizado_por)).size(12).style(text::secondary));
                        if !c.descricao.is_empty() {
                            corpo = corpo.push(text(c.descricao.as_str()).size(14));
                        }
                        corpo = corpo.push(view_itens(c, &f.respostas));
                    }
                    Some(c) => {
                        topo = topo.push(
                            text(format!("A checklist {} não veio do servidor (foi excluída?). Atualize a produção.", c.nome))
                                .size(15)
                                .style(text::danger),
                        );
                        return topo.into();
                    }
                    None => {
                        corpo = corpo.push(text("Sem CheckList Criticidade nos Dados P/ OP do produto.").size(14).style(text::warning));
                    }
                }
                corpo = corpo.push(text("FIQI").size(18).font(negrito()));
                corpo = match fiqi {
                    Some(fq) if fq.encontrada => corpo.push(self.view_fiqi(fq)),
                    Some(fq) => corpo.push(
                        text(format!("A FIQI {} não veio do servidor (foi excluída?).", fq.nome)).size(14).style(text::warning),
                    ),
                    None => corpo.push(text("Sem FIQI nos Dados P/ OP do produto.").size(14).style(text::warning)),
                };
                (topo, corpo)
            }
            Conteudo::Fiqi(fq) => {
                let mut topo = column![cabecalho(&fq.nome)].spacing(8);
                if !fq.encontrada {
                    topo = topo.push(
                        text("Essa FIQI não veio do servidor (foi excluída?). Atualize a produção.").size(15).style(text::danger),
                    );
                    return topo.into();
                }
                topo = topo.push(
                    text("Confira a FIQI abaixo. A assinatura registra que ela foi verificada.").size(14).style(text::secondary),
                );
                (topo, column![self.view_fiqi(fq)])
            }
        };
        let corpo = corpo.push(
            column![
                text("Observações (opcional)").size(14).font(negrito()),
                text_input("Escreva aqui se precisar", &f.observacoes).on_input(Message::SetupObs).size(16).padding(10),
            ]
            .spacing(6),
        );

        // Rodapé: assinatura e conclusão.
        let podem = self.assinantes(doc);
        let faltam = f.faltam();
        let assinatura: Element<'_, Message> = if let Some(a) = &f.assinatura {
            row![
                text(format!("✔ Assinado por {} ({}) em {}", a.nome, a.cargos, setup::data_hora(&a.em)))
                    .size(16)
                    .font(negrito())
                    .style(text::success)
                    .width(Fill),
                button(text("Trocar assinatura").size(13))
                    .padding([6, 12])
                    .style(button::secondary)
                    .on_press_maybe((!f.salvando).then_some(Message::SetupAssinar)),
            ]
            .spacing(10)
            .align_y(Center)
            .into()
        } else if f.assinando {
            let mut c = column![
                text(if f.conferindo { "Conferindo a tag..." } else { "Passe a tag RFID de quem vai assinar." })
                    .size(18)
                    .font(negrito()),
                text(format!("Podem assinar: {}.", self.nomes_cargos(podem))).size(13).style(text::secondary),
            ]
            .spacing(4);
            if self.rfid.conectado == Some(false) {
                c = c.push(text("Leitor RFID não encontrado neste computador.").size(13).style(text::warning));
            }
            if let Some(e) = &self.rfid.erro {
                c = c.push(text(format!("Leitor RFID: {e}")).size(13).style(text::danger));
            }
            row![
                c.width(Fill),
                button(text("Cancelar assinatura").size(13))
                    .padding([6, 12])
                    .style(button::secondary)
                    .on_press(Message::SetupCancelarAssinatura),
            ]
            .spacing(10)
            .align_y(Center)
            .into()
        } else {
            let (dica, estilo): (String, EstiloTexto) = if podem.is_empty() {
                ("Nenhum cargo pode assinar: defina em Configurações > Gerir permissões.".into(), text::danger)
            } else if faltam > 0 {
                (format!("Responda todos os itens para assinar (falta(m) {faltam})."), text::warning)
            } else {
                (format!("Podem assinar: {}.", self.nomes_cargos(podem)), text::secondary)
            };
            row![
                button(text("ASSINAR").size(20).font(negrito()))
                    .padding([12, 32])
                    .style(button::primary)
                    .on_press_maybe((!podem.is_empty() && faltam == 0).then_some(Message::SetupAssinar)),
                text(dica).size(14).style(estilo).width(Fill),
            ]
            .spacing(16)
            .align_y(Center)
            .into()
        };
        let concluir = button(text(if f.salvando { "CONCLUINDO..." } else { "CONCLUIR" }).size(20).font(negrito()))
            .padding([12, 32])
            .style(button::success)
            .on_press_maybe(f.pode_concluir().then_some(Message::SetupConcluir));
        let mut rodape =
            column![row![container(assinatura).width(Fill), concluir].spacing(16).align_y(Center)].spacing(8);
        if f.assinatura.is_none() {
            rodape = rodape.push(text("CONCLUIR só é liberado depois da assinatura.").size(12).style(text::secondary));
        }
        if let Some((erro, msg)) = &f.aviso {
            let estilo: EstiloTexto = if *erro { text::danger } else { text::success };
            rodape = rodape.push(text(msg.as_str()).size(14).style(estilo));
        }
        column![
            topo,
            scrollable(corpo).spacing(8).height(Fill),
            container(rodape).padding(14).width(Fill).style(container::bordered_box),
        ]
        .spacing(14)
        .into()
    }

    /// Documento já assinado: o que foi respondido (ou a FIQI) e quem assinou.
    fn view_setup_concluida<'a>(
        &'a self,
        (doc, op, id, vol): Chave,
        p: &'a Preenchida,
        cabecalho: iced::widget::Row<'a, Message>,
    ) -> Element<'a, Message> {
        let mut topo = column![cabecalho].spacing(8);
        if let Some(s) = &self.status_setup {
            topo = topo.push(text(s.as_str()).size(15).font(negrito()).style(text::success));
        }
        topo = topo.push(
            text(format!(
                "✔ Assinado por {} ({}) em {}",
                p.assinado_nome,
                p.assinado_cargos.join(", "),
                setup::data_hora(&p.assinado_em)
            ))
            .size(16)
            .font(negrito())
            .style(text::success),
        );
        let mut info = vec![format!("Concluída em {}", setup::data_hora(&p.concluido_em))];
        info.extend(p.injetora.as_ref().map(|i| format!("Injetora {i}")));
        info.extend(p.operador_nome.as_ref().map(|o| format!("Operador {o}")));
        info.extend(p.terminal.as_ref().map(|t| format!("Terminal {t}")));
        info.push(format!("Versão {}", p.versao));
        topo = topo.push(text(info.join(" · ")).size(13).style(text::secondary));

        let mut itens = column![].spacing(6);
        if !p.observacoes.is_empty() {
            itens = itens.push(secao("Observações de quem assinou", &p.observacoes));
        }
        for (i, r) in p.respostas.iter().enumerate() {
            itens = itens.push(
                container(
                    row![
                        text(format!("{}.", i + 1)).size(15).font(negrito()).width(40),
                        text(r.descricao.as_str()).size(15).width(Fill),
                        text(r.resposta.as_str()).size(16).font(negrito()),
                    ]
                    .spacing(12)
                    .align_y(Center),
                )
                .padding([8, 14])
                .width(Fill)
                .style(container::rounded_box),
            );
        }
        // FIQI: mostra como está hoje, para consulta.
        if doc == Doc::Fiqi
            && let Some(fq) = self.painel.as_ref().and_then(|pn| pn.ops.iter().find(|o| o.codigo == op)).and_then(|o| {
                fiqis_da_op(o).into_iter().find(|f| f.id == id)
            })
        {
            if fq.versao != p.versao {
                itens = itens.push(
                    text(format!("A FIQI mudou depois da assinatura (assinada a versão {}, hoje é a {}).", p.versao, fq.versao))
                        .size(13)
                        .style(text::warning),
                );
            }
            itens = itens.push(self.view_fiqi(fq));
        }
        // Verificação de qualidade: a FIQI do produto como está hoje.
        if doc == Doc::Qualidade
            && let Some(fq) = self
                .painel
                .as_ref()
                .and_then(|pn| pn.ops.iter().find(|o| o.codigo == op))
                .zip(vol)
                .and_then(|(o, v)| volume_da_op(o, v))
                .and_then(|(l, _)| match &l.dados_op {
                    SituacaoDadosOp::Cadastrado(d) => d.fiqi.as_ref().filter(|f| f.encontrada),
                    _ => None,
                })
        {
            itens = itens.push(text("FIQI (como está hoje)").size(18).font(negrito())).push(self.view_fiqi(fq));
        }
        column![topo, scrollable(itens).spacing(8).height(Fill)].spacing(14).into()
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

    /// Aviso de botão com permissão: pede a tag de quem pode.
    fn view_pedido_permissao<'a>(&'a self, p: &'a PedidoPermissao) -> Element<'a, Message> {
        let mut col = column![
            text("Permissão necessária").size(20).font(negrito()),
            text(format!("\"{}\" é só para: {}.", p.botao.nome(), self.nomes_cargos(&p.cargos))).size(15),
            text(if p.buscando { "Conferindo a tag..." } else { "Passe a tag RFID de alguém com um desses cargos." })
                .size(16)
                .font(negrito()),
        ]
        .spacing(12);
        if self.rfid.conectado == Some(false) {
            col = col.push(text("Leitor RFID não encontrado neste computador.").size(13).style(text::warning));
        }
        if let Some(e) = &self.rfid.erro {
            col = col.push(text(format!("Leitor RFID: {e}")).size(13).style(text::danger));
        }
        if let Some(a) = &p.aviso {
            col = col.push(text(a.as_str()).size(14).style(text::danger));
        }
        col.push(
            row![space::horizontal(), button(text("Cancelar").size(14)).padding([6, 16]).style(button::secondary).on_press(Message::CancelarPermissao)],
        )
        .into()
    }

    /// Abas Geral e Gerir permissões.
    fn view_configuracoes(&self) -> Element<'_, Message> {
        let mut abas = row![].spacing(6);
        for (a, rotulo) in [(CfgAba::Geral, "Geral"), (CfgAba::Permissoes, "Gerir permissões")] {
            let estilo: EstiloBotao = if self.cfg_aba == a { button::primary } else { button::secondary };
            abas = abas.push(button(text(rotulo).size(14)).padding([6, 16]).style(estilo).on_press(Message::CfgAba(a)));
        }
        let corpo = match self.cfg_aba {
            CfgAba::Geral => self.view_cfg_geral(),
            CfgAba::Permissoes => self.view_permissoes(),
        };
        column![abas, corpo].spacing(14).into()
    }

    /// Permissões dos botões: cargos do RH (e quem os tem) e os cargos de cada botão.
    fn view_permissoes(&self) -> Element<'_, Message> {
        let p = &self.perm_edicao;
        let titulo = |s: &'static str| text(s).size(18).font(negrito());
        let ajuda = |s: &'static str| text(s).size(13).style(text::secondary);
        fn cartao(c: Column<'_, Message>) -> container::Container<'_, Message> {
            container(c).padding(16).width(Fill).style(container::rounded_box)
        }

        // Cargos do RH (só leitura: são criados no RH)
        let mut cargos_col = column![
            titulo("Cargos do RH"),
            ajuda("Os cargos e quem os tem vêm das informações adicionais do RH. Para mudar, altere lá."),
        ]
        .spacing(10);
        let lista = match &self.cargos {
            None => {
                cargos_col = cargos_col.push(text("Buscando os cargos no RH...").size(13).style(text::secondary));
                None
            }
            Some(Err(e)) => {
                cargos_col = cargos_col.push(text(format!("Não consegui buscar os cargos: {e}")).size(13).style(text::danger));
                None
            }
            Some(Ok((c, pessoas))) => Some((c, pessoas)),
        };
        if let Some((c, pessoas)) = lista {
            if c.lista.is_empty() {
                cargos_col = cargos_col.push(text("Nenhum cargo cadastrado no RH.").size(13).style(text::warning));
            }
            for cargo in &c.lista {
                let mut nomes: Vec<String> = c
                    .quem_tem(&cargo.id)
                    .map(|cpf| pessoas.iter().find(|f| &f.cpf == cpf).map_or_else(|| format!("CPF {cpf}"), |f| f.nome.clone()))
                    .collect();
                nomes.sort();
                let quem = if nomes.is_empty() { "ninguém".to_string() } else { nomes.join(", ") };
                cargos_col = cargos_col.push(
                    row![
                        text(cargo.nome.as_str()).size(15).font(negrito()).width(260),
                        text(quem).size(14).width(Fill),
                    ]
                    .spacing(10),
                );
            }
        }

        // Regras dos botões
        let mut regras = column![
            titulo("Regras dos botões"),
            ajuda("Sem cargo marcado, o botão é livre. Marcando cargos, o clique pede a tag RFID de alguém com um deles."),
        ]
        .spacing(12);
        for b in Botao::TODOS {
            let marcados = p.exigidos(b).unwrap_or_default();
            let mut caixas: Vec<Element<'_, Message>> = Vec::new();
            if let Some((c, _)) = lista {
                for cargo in &c.lista {
                    let id = cargo.id.clone();
                    caixas.push(
                        iced::widget::checkbox(marcados.contains(&cargo.id))
                            .label(cargo.nome.as_str())
                            .text_size(14)
                            .on_toggle(move |_| Message::PermCargo(b, id.clone()))
                            .into(),
                    );
                }
            }
            // Cargo marcado que sumiu do RH: aparece para poder desmarcar.
            for id in marcados.iter().filter(|id| lista.is_none_or(|(c, _)| !c.lista.iter().any(|x| &x.id == *id))) {
                let id2 = id.clone();
                caixas.push(
                    iced::widget::checkbox(true)
                        .label(self.nomes_cargos(std::slice::from_ref(id)))
                        .text_size(14)
                        .on_toggle(move |_| Message::PermCargo(b, id2.clone()))
                        .into(),
                );
            }
            let situacao = if marcados.is_empty() {
                text("Livre").size(13).style(text::secondary)
            } else {
                text("Com permissão").size(13).style(text::warning)
            };
            regras = regras.push(
                row![
                    text(b.nome()).size(14).width(340),
                    container(situacao).width(110),
                    iced::widget::Row::with_children(caixas).spacing(18).width(Fill).wrap(),
                ]
                .spacing(10)
                .align_y(Center),
            );
        }

        // Quem assina os documentos das OPs (Checklist Setup e FIQI)
        let mut assinam = column![
            titulo("Assinaturas dos documentos da OP"),
            ajuda("Cargos que podem assinar cada documento. Sem cargo marcado, ninguém consegue assinar (nem concluir)."),
        ]
        .spacing(12);
        for doc in Doc::TODOS {
            let marcados = p.assinantes(doc.regra());
            let mut caixas: Vec<Element<'_, Message>> = Vec::new();
            if let Some((c, _)) = lista {
                for cargo in &c.lista {
                    let id = cargo.id.clone();
                    caixas.push(
                        iced::widget::checkbox(marcados.contains(&cargo.id))
                            .label(cargo.nome.as_str())
                            .text_size(14)
                            .on_toggle(move |_| Message::PermAssinante(doc, id.clone()))
                            .into(),
                    );
                }
            }
            // Cargo marcado que sumiu do RH: aparece para poder desmarcar.
            for id in marcados.iter().filter(|id| lista.is_none_or(|(c, _)| !c.lista.iter().any(|x| &x.id == *id))) {
                let id2 = id.clone();
                caixas.push(
                    iced::widget::checkbox(true)
                        .label(self.nomes_cargos(std::slice::from_ref(id)))
                        .text_size(14)
                        .on_toggle(move |_| Message::PermAssinante(doc, id2.clone()))
                        .into(),
                );
            }
            let situacao = if marcados.is_empty() {
                text("Ninguém assina").size(13).style(text::danger)
            } else {
                text("Com cargo").size(13).style(text::success)
            };
            assinam = assinam.push(
                row![
                    text(format!("Assinar a {}", doc.titulo())).size(14).width(340),
                    container(situacao).width(110),
                    iced::widget::Row::with_children(caixas).spacing(18).width(Fill).wrap(),
                ]
                .spacing(10)
                .align_y(Center),
            );
        }

        // Salvar
        let salvo = self.permissoes.as_ref().map(|d| &d.dados);
        let mudou = salvo.map_or(*p != Permissoes::default(), |s| s != p);
        let mut barra = row![
            button(text(if self.salvando_perm { "Salvando..." } else { "Salvar" }).size(14))
                .padding([8, 18])
                .style(button::primary)
                .on_press_maybe((mudou && !self.salvando_perm).then_some(Message::PermSalvar)),
            button(text("Descartar mudanças").size(14))
                .padding([8, 14])
                .style(button::secondary)
                .on_press_maybe(mudou.then_some(Message::PermDescartar)),
        ]
        .spacing(10)
        .align_y(Center);
        if mudou {
            barra = barra.push(text("Há mudanças não salvas.").size(13).style(text::warning));
        }
        if let Some((erro, msg)) = &self.status_perm {
            let estilo: EstiloTexto = if *erro { text::danger } else { text::success };
            barra = barra.push(text(msg.as_str()).size(13).style(estilo));
        }
        if let Some(e) = &self.erro_permissoes {
            barra = barra.push(text(format!("Não consegui ler as permissões do servidor: {e}")).size(13).style(text::danger));
        }

        scrollable(
            column![barra, cartao(cargos_col), cartao(regras), cartao(assinam)].spacing(16),
        )
        .spacing(8)
        .into()
    }

    fn view_cfg_geral(&self) -> Element<'_, Message> {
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
/// Itens da checklist sendo preenchida: um botão por opção (a marcada em azul);
/// o número fica vermelho enquanto o item não tem resposta.
fn view_itens<'a>(c: &'a Checklist, respostas: &'a [Option<String>]) -> Column<'a, Message> {
    let mut itens = column![].spacing(8);
    for (i, (item, resp)) in c.itens.iter().zip(respostas).enumerate() {
        let opcoes = item.opcoes.iter().map(|o| {
            let marcada = resp.as_ref() == Some(o);
            let estilo: EstiloBotao = if marcada { button::primary } else { button::secondary };
            let rotulo = if marcada { format!("✔ {o}") } else { o.clone() };
            button(text(rotulo).size(16)).padding([10, 20]).style(estilo).on_press(Message::SetupResposta(i, o.clone())).into()
        });
        let numero = text(format!("{}.", i + 1)).size(16).font(negrito()).width(40);
        let numero = if resp.is_none() { numero.style(text::danger) } else { numero };
        itens = itens.push(
            container(
                row![numero, text(item.descricao.as_str()).size(16).width(Fill), iced::widget::Row::with_children(opcoes).spacing(8)]
                    .spacing(12)
                    .align_y(Center),
            )
            .padding([10, 14])
            .width(Fill)
            .style(container::rounded_box),
        );
    }
    itens
}

fn nome_item(l: &Linha) -> String {
    if l.codigo_proprio.is_empty() { l.descricao.clone() } else { format!("{} · {}", l.codigo_proprio, l.descricao) }
}

/// Quantidades e tempos dos itens mostrados (todos no GERAL, ou o escolhido), em
/// duas linhas com as colunas alinhadas: pedido/feito/falta e, embaixo, os tempos.
/// "13.000 pç (em máquina: 9.400 pç · 94 volumes)": o feito parcial e o que ainda
/// não saiu em palets (`em_maquina`: peças, volumes).
fn feito_parcial(feito: f64, (pecas, volumes): (f64, usize)) -> String {
    let n = producao::numero;
    let s = if volumes == 1 { "" } else { "s" };
    format!("{} pç (em máquina: {} pç · {volumes} volume{s})", n(feito, 3), n(pecas, 3))
}

fn view_resumo<'a>(linhas: &[&'a Linha]) -> Element<'a, Message> {
    const COLUNA: f32 = 280.0;
    let n = producao::numero;
    let soma = |f: fn(&Linha) -> f64| linhas.iter().map(|l| f(l)).sum::<f64>();
    let (quant, feito, falta) = (soma(|l| l.quant), soma(|l| l.feito), soma(Linha::falta));
    let em_maquina = (soma(Linha::em_maquina), linhas.iter().map(|l| l.volumes_em_maquina()).sum::<usize>());
    let pecas = row![
        dado("Pedido total", format!("{} pç", n(quant, 3))).width(COLUNA),
        dado("Feito parcial", feito_parcial(feito, em_maquina)).width(COLUNA),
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
    if let [l] = linhas {
        col = col.push(text(nome_item(l)).size(20).font(negrito()));
    }
    col.push(pecas).push(tempos).push(pesos).into()
}

/// Um item da OP. `com_quantidades`: mostra também pedido/feito/falta/tempos dele
/// (no GERAL com vários itens; senão já estão no resumo da OP).
/// `chave`: (OP, posição do item), para abrir/esconder a tabela de insumos (`insumos_aberto`)
/// e trocar a janela (`janela`) da tabela "Volumes lançados" (`grade`: linhas, colunas).
fn view_linha<'a>(
    l: &'a Linha,
    com_quantidades: bool,
    chave: (i64, usize),
    insumos_aberto: bool,
    grade: (usize, usize),
    janela: usize,
    extras: ExtrasLinha<'a>,
) -> Element<'a, Message> {
    let n = producao::numero;
    let peso = |kg: f64| if l.peso_un > 0.0 { peso_fmt(kg) } else { "sem peso".into() };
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
            .push(dado("Feito parcial", feito_parcial(l.feito, (l.em_maquina(), l.volumes_em_maquina()))))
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
    // Sem as quantidades (item sozinho), o nome já está em cima do resumo da OP.
    let mut col = column![].spacing(8);
    if com_quantidades {
        col = col.push(text(nome_item(l)).size(15).font(negrito()));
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
    // Palets fechados do item: abre/fecha no botão.
    let (op, item) = chave;
    let rotulo = if extras.retiradas_aberto { "▾ Esconder retiradas" } else { "▸ Mostrar retiradas" };
    let k = extras.palets.len();
    col = col.push(
        button(text(format!("{rotulo} ({k} palet{})", if k == 1 { "" } else { "s" })).size(13))
            .padding([4, 10])
            .style(button::secondary)
            .on_press(Message::AlternarRetiradas(op, item)),
    );
    if extras.retiradas_aberto {
        col = col.push(view_retiradas(l, &extras.palets));
    }
    col.push(view_volumes(l, chave, grade, janela, &extras.verificados)).into()
}

/// O que `view_linha` precisa além do item: volumes verificados, palets e se
/// a relação de palets está aberta.
struct ExtrasLinha<'a> {
    verificados: HashSet<usize>,
    palets: Vec<&'a Palet>,
    retiradas_aberto: bool,
}

/// Relação dos palets fechados do item (volumes, peças, quem retirou), com
/// alterar e apagar, e os totais retirados e em máquina.
fn view_retiradas<'a>(l: &'a Linha, palets: &[&'a Palet]) -> Element<'a, Message> {
    let n = producao::numero;
    if palets.is_empty() {
        return text("Nenhum palet fechado neste item.").size(13).style(text::secondary).into();
    }
    // Peças pelos volumes lançados de agora (se algum sumiu, vale o que o palet guardou).
    let pecas = |p: &Palet| {
        let faixa: Vec<f64> = l.volumes.iter().enumerate().filter(|(i, _)| p.contem(i + 1)).map(|(_, v)| v.quant).collect();
        if faixa.len() == p.volumes() { faixa.iter().sum() } else { p.quant }
    };
    let cab = |s: &'static str| text(s).size(12).font(negrito());
    let cel = |s: String| text(s).size(13);
    let linhas: Vec<(usize, &Palet)> = palets.iter().copied().enumerate().map(|(i, p)| (i + 1, p)).collect();
    let colunas = [
        table::column(cab("Palet"), move |(i, _): (usize, &Palet)| cel(format!("{i}º"))).align_x(Horizontal::Right),
        table::column(cab("Volumes"), move |(_, p): (usize, &Palet)| cel(format!("{} a {}", p.volume_inicio, p.volume_fim))),
        table::column(cab("Qtd volumes"), move |(_, p): (usize, &Palet)| cel(p.volumes().to_string())).align_x(Horizontal::Right),
        table::column(cab("Peças"), move |(_, p): (usize, &Palet)| cel(format!("{} pç", n(pecas(p), 3)))).align_x(Horizontal::Right),
        table::column(cab("Retirado por"), move |(_, p): (usize, &Palet)| {
            let mut c = column![cel(p.retirador_nome.clone())];
            if let (Some(quem), Some(em)) = (&p.alterado_nome, &p.alterado_em) {
                c = c.push(text(format!("alterado por {quem} · {}", setup::data_hora(em))).size(11).style(text::secondary));
            }
            c
        }),
        table::column(cab("Quando"), move |(_, p): (usize, &Palet)| cel(setup::data_hora(&p.retirado_em))),
        table::column(cab(""), move |(_, p): (usize, &Palet)| {
            row![
                button(text("Alterar").size(12)).padding([3, 10]).style(button::secondary).on_press(Message::AlterarPalet(p.id)),
                button(text("Apagar").size(12)).padding([3, 10]).style(button::danger).on_press(Message::ApagarPalet(p.id)),
            ]
            .spacing(6)
        }),
    ];
    let (vols, total): (usize, f64) = palets.iter().fold((0, 0.0), |(v, t), p| (v + p.volumes(), t + pecas(p)));
    let totais = text(format!(
        "Total retirado: {} palet(s) · {vols} volumes · {} pç   ·   Em máquina: {} volumes · {} pç",
        palets.len(),
        n(total, 3),
        l.volumes_em_maquina(),
        n(l.em_maquina(), 3)
    ))
    .size(13)
    .font(negrito());
    column![table(colunas, linhas).padding_x(8).padding_y(4).width(Fill), totais].spacing(6).into()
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

/// Situação do volume `n` (1 = primeiro) de `previstos` para a Qualidade.
fn qualidade_volume(n: usize, previstos: usize, criticidade: Option<i64>, verificado: bool) -> Qualidade {
    match (verificado, producao::inspecionar(n, previstos, criticidade)) {
        (true, _) => Qualidade::Verificado,
        (false, true) => Qualidade::Verificar,
        (false, false) => Qualidade::Dispensado,
    }
}

/// Volume que já saiu em palet: letras brancas (no tema claro, a cor normal do texto).
fn texto_retirado(t: &Theme) -> text::Style {
    let p = t.extended_palette();
    text::Style { color: Some(if p.is_dark { iced::Color::WHITE } else { p.background.base.text }) }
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
/// `verificados`: números dos volumes já verificados pela Qualidade (verdes).
/// Clicar numa linha abre o menu de ações do volume.
fn view_volumes<'a>(
    l: &'a Linha,
    (op, item): (i64, usize),
    grade: (usize, usize),
    janela: usize,
    verificados: &HashSet<usize>,
) -> Element<'a, Message> {
    let cod = l.cod_produto;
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
    let qualidade = |n: usize| qualidade_volume(n, previstos, criticidade, verificados.contains(&n));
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
        text("· letras:").size(12).style(text::secondary),
        text("em máquina").size(12).style(text::warning),
        text("retirado em palet").size(12).style(texto_retirado),
    ]
    .spacing(5)
    .align_y(Center);
    topo = topo.push(legenda);

    let (linhas, colunas) = grade;
    let inicio = janela * linhas * colunas;
    let cab = |s: &'static str| text(s).size(12).font(negrito());
    // Letras: amarelas = ainda na máquina; brancas = já saiu em palet.
    let retirados = &l.retirados;
    let cel = move |n: usize, s: String| text(s).size(13).style(if retirados.contains(&n) { texto_retirado } else { text::warning });
    let tabelas = l.volumes[inicio..]
        .iter()
        .enumerate()
        .map(|(i, v)| (inicio + i + 1, v, qualidade(inicio + i + 1)))
        .take(linhas * colunas)
        .collect::<Vec<_>>()
        .chunks(linhas)
        .map(|parte| {
            // Clicar em qualquer célula da linha abre o menu de ações do volume.
            let celula = move |n: usize, e: Element<'static, Message>| -> Element<'static, Message> {
                match cod {
                    Some(cod_produto) => mouse_area(e)
                        .interaction(iced::mouse::Interaction::Pointer)
                        .on_press(Message::MenuVolume(op, Vol { linha: item, cod_produto, n }))
                        .on_right_press(Message::MenuVolume(op, Vol { linha: item, cod_produto, n }))
                        .into(),
                    None => e,
                }
            };
            type L<'v> = (usize, &'v Volume, Qualidade);
            let colunas = [
                table::column(cab("Volume"), move |(i, _, _): L<'_>| celula(i, cel(i, i.to_string()).into()))
                    .align_x(Horizontal::Right),
                table::column(cab("Quant"), move |(i, v, _): L<'_>| {
                    celula(i, cel(i, format!("{} pç", producao::numero(v.quant, 3))).into())
                })
                .align_x(Horizontal::Right),
                table::column(cab("Operador"), move |(i, v, _): L<'_>| celula(i, cel(i, v.operador.clone()).into())),
                table::column(cab("Data/Hora"), move |(i, v, _): L<'_>| celula(i, cel(i, v.em.clone()).into())),
                table::column(cab("Qualidade"), move |(i, _, q): L<'_>| celula(i, bolinha(q)))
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

/// Altura dos botões da OP (CHECKLIST CRITICIDADE, CHECKLIST SETUP e FIQI):
/// a mesma nos três, com espaço para a linha de baixo quebrar em duas.
const ALTURA_BOTAO_OP: f32 = 54.0;

/// Botão da OP: título em negrito e uma linha de situação embaixo, centralizados.
/// Ocupa a largura que tiver (os três dividem a fileira por igual).
fn botao_da_op<'a>(titulo: &'a str, sub: String, estilo: EstiloBotao, msg: Option<Message>) -> Element<'a, Message> {
    let conteudo = column![text(titulo).size(12).font(negrito()), text(sub).size(10).align_x(Horizontal::Center)]
        .spacing(1)
        .align_x(Center)
        .width(Fill);
    button(container(conteudo).center_y(Fill).width(Fill))
        .padding([4, 12])
        .width(Fill)
        .height(ALTURA_BOTAO_OP)
        .style(estilo)
        .on_press_maybe(msg)
        .into()
}

/// Checklists Setup dos Dados P/ OP dos produtos da OP, sem repetir (na ordem dos itens).
fn checklists_setup(op: &OpMaquina) -> Vec<&Checklist> {
    let mut lista: Vec<&Checklist> = Vec::new();
    for l in &op.itens {
        if let SituacaoDadosOp::Cadastrado(d) = &l.dados_op
            && let Some(c) = &d.checklist_setup
            && !lista.iter().any(|x| x.id == c.id)
        {
            lista.push(c);
        }
    }
    lista
}

/// FIQIs dos Dados P/ OP dos produtos da OP, sem repetir (na ordem dos itens).
fn fiqis_da_op(op: &OpMaquina) -> Vec<&Fiqi> {
    let mut lista: Vec<&Fiqi> = Vec::new();
    for l in &op.itens {
        if let SituacaoDadosOp::Cadastrado(d) = &l.dados_op
            && let Some(f) = &d.fiqi
            && !lista.iter().any(|x| x.id == f.id)
        {
            lista.push(f);
        }
    }
    lista
}

/// Documentos da OP para os botões: (id, nome).
fn docs_da_op(op: &OpMaquina, doc: Doc) -> Vec<(i64, &str)> {
    match doc {
        Doc::Setup => checklists_setup(op).into_iter().map(|c| (c.id, c.nome.as_str())).collect(),
        Doc::Fiqi => fiqis_da_op(op).into_iter().map(|f| (f.id, f.nome.as_str())).collect(),
        // Fica no menu de cada volume, não nos botões da OP.
        Doc::Qualidade => Vec::new(),
    }
}

/// Item e volume `vol` da OP (`None` = não está mais na OP).
fn volume_da_op(op: &OpMaquina, vol: Vol) -> Option<(&Linha, &Volume)> {
    let l = op.itens.get(vol.linha).filter(|l| l.cod_produto == Some(vol.cod_produto))?;
    Some((l, l.volumes.get(vol.n.checked_sub(1)?)?))
}

/// O documento `id` da OP (ou do volume `vol`), para preencher/assinar.
fn conteudo_da_op(op: &OpMaquina, doc: Doc, id: i64, vol: Option<Vol>) -> Option<Conteudo> {
    match doc {
        Doc::Setup => checklists_setup(op).into_iter().find(|c| c.id == id).cloned().map(Conteudo::Setup),
        Doc::Fiqi => fiqis_da_op(op).into_iter().find(|f| f.id == id).cloned().map(Conteudo::Fiqi),
        Doc::Qualidade => {
            let vol = vol?;
            let (l, v) = volume_da_op(op, vol)?;
            let SituacaoDadosOp::Cadastrado(d) = &l.dados_op else { return None };
            Some(Conteudo::Qualidade {
                vol,
                quant: v.quant,
                produto: nome_item(l),
                checklist: d.checklist_criticidade.clone().map(Box::new),
                fiqi: d.fiqi.clone().map(Box::new),
            })
        }
    }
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

    /// Painel à direita da OP, para o operador: de cada FIQI dos itens mostrados
    /// (sem repetir), a instrução de operação em cima e as fotos/anexos (com as
    /// descrições) embaixo.
    fn view_fiqi_operador<'a>(&'a self, linhas: &[&'a Linha]) -> Element<'a, Message> {
        let mut fiqis: Vec<&'a Fiqi> = Vec::new();
        let mut sem = false;
        for l in linhas {
            match &l.dados_op {
                SituacaoDadosOp::Cadastrado(d) => match &d.fiqi {
                    Some(f) if !fiqis.iter().any(|x| x.id == f.id) => fiqis.push(f),
                    Some(_) => {}
                    None => sem = true,
                },
                _ => sem = true,
            }
        }
        let mut col = column![].spacing(14);
        if fiqis.is_empty() {
            col = col.push(text("Sem FIQI nos Dados P/ OP.").size(14).style(text::secondary));
        } else if sem {
            col = col.push(text("Algum item mostrado não tem FIQI nos Dados P/ OP.").size(12).style(text::warning));
        }
        for f in fiqis {
            if !f.encontrada {
                col = col.push(text(format!("A FIQI {} não veio do servidor (foi excluída?).", f.nome)).size(14).style(text::warning));
                continue;
            }
            let instrucao = if f.operacao.trim().is_empty() {
                text("Sem instrução de operação na FIQI.").size(14).style(text::secondary)
            } else {
                text(f.operacao.as_str()).size(16)
            };
            col = col.push(
                column![
                    row![
                        text("Instrução de operação").size(16).font(negrito()),
                        text(format!("FIQI: {}", f.nome)).size(12).style(text::secondary),
                    ]
                    .spacing(12)
                    .align_y(Center),
                    instrucao,
                ]
                .spacing(6),
            );
            col = col.push(text(format!("Fotos e anexos ({})", f.anexos.len())).size(16).font(negrito()));
            if f.anexos.is_empty() {
                col = col.push(text("Nenhum anexo na FIQI.").size(14).style(text::secondary));
            } else {
                col = col.push(iced::widget::Row::with_children(f.anexos.iter().map(|a| self.view_anexo(a))).spacing(12).wrap());
            }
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
