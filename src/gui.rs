//! Interface gráfica (iced, tema Gruvbox): tela inicial e aba Configurações
//! protegida por senha (`SENHA_CONFIG` no `.env`).

use std::collections::VecDeque;

use iced::{
    Alignment::Center,
    Background, Border, Element, Font,
    Length::{Fill, FillPortion},
    Subscription, Task, Theme, font,
    alignment::Horizontal,
    widget::{
        Column, button, center, column, container, operation, pick_list, row, scrollable, space, table, text, text_input,
    },
};

use crate::{
    balanca::{self, Ajuste, Evento, Montador, Pedido, Peso},
    conexao::{self, Estado},
    config::{self, TipoTerminal},
    operador::{self, Operador},
    producao::{self, Dados, Insumo, Linha, Painel},
    rfid,
};

const NEGRITO: Font = Font { weight: font::Weight::Bold, ..Font::DEFAULT };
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
    iced::application(App::boot, App::update, App::view)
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
    Bloquear,
    // Configurações
    CfgTipo(TipoTerminal),
    CfgUrl(String),
    CfgSalvarUrl,
    CfgUrlPadrao,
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

    cfg_url: String,
    /// Resultado do último "Salvar" (erro?, mensagem).
    status_tipo: Option<(bool, String)>,
    status_url: Option<(bool, String)>,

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
            cfg_url: cfg.servidor_url.unwrap_or_default(),
            status_tipo: None,
            status_url: None,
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
        };
        // A produção é buscada quando a conexão abre (aviso "conectado" do servidor).
        (app, Task::none())
    }

    fn subscription(&self) -> Subscription<Message> {
        let conexao = Subscription::run_with((self.servidor.clone(), self.tipo), conexao::fluxo).map(Message::Conexao);
        // Terminal de Injeção não tem balança (nem abre a porta); tem o leitor RFID.
        if !self.usa_balanca() {
            let rfid = Subscription::run_with(rfid::leitor(), rfid::fluxo).map(Message::Rfid);
            return Subscription::batch([conexao, rfid]);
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
                        let quando = chrono::Local::now().format("%d/%m/%Y %H:%M:%S").to_string();
                        r.tags.push_front(LeituraTag { n, tag: tag.clone(), quando, dono: Dono::Buscando });
                        r.tags.truncate(MAX_TAGS);
                        return Task::perform(operador::buscar_async(self.servidor.clone(), tag), move |d| {
                            Message::Operador(n, d)
                        });
                    }
                }
            }
            Message::Operador(n, d) => {
                if let Some(l) = self.rfid.tags.iter_mut().find(|l| l.n == n) {
                    l.dono = match d {
                        Ok(Some(o)) => Dono::Achado(o),
                        Ok(None) => Dono::NaoRegistrada,
                        Err(e) => Dono::Erro(e),
                    };
                }
            }
            Message::Senha(s) => {
                self.senha = s;
                self.erro_senha = None;
            }
            Message::Desbloquear => match config::senha_config() {
                Some(certa) if self.senha == certa => {
                    self.desbloqueado = true;
                    self.senha.clear();
                    self.erro_senha = None;
                }
                Some(_) => {
                    self.senha.clear();
                    self.erro_senha = Some("Senha incorreta.".into());
                    return operation::focus(ID_SENHA);
                }
                None => self.erro_senha = Some("SENHA_CONFIG não está definida no .env.".into()),
            },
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
        Task::perform(producao::carregar_async(self.servidor.clone(), self.injetora.clone()), move |r| {
            Message::Producao(n, r)
        })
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
        column![self.view_cabecalho(), container(corpo).padding(20).width(Fill).height(Fill)].into()
    }

    fn view_cabecalho(&self) -> Element<'_, Message> {
        let area = self.tipo.map_or_else(|| "Tipo de terminal não definido".to_string(), |t| format!("Terminal de {t}"));
        let mut abas = row![].spacing(4);
        for (aba, rotulo) in [(Aba::Inicio, "Início"), (Aba::Configuracoes, "Configurações")] {
            let estilo: EstiloBotao = if self.aba == aba { button::primary } else { button::text };
            abas = abas.push(button(text(rotulo).size(15)).padding([6, 16]).style(estilo).on_press(Message::Aba(aba)));
        }
        let topo = row![
            column![
                text("Terminal de Operação").size(24).font(NEGRITO),
                text(area).size(14).style(text::secondary),
            ]
            .spacing(2),
            space::horizontal(),
            self.view_indicador_conexao(),
            button(text(if self.escuro { "Tema claro" } else { "Tema escuro" }).size(13))
                .on_press(Message::AlternarTema)
                .style(button::text),
        ]
        .spacing(16)
        .align_y(Center);

        container(column![topo, abas].spacing(12))
            .padding([14, 20])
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
        let titulo = self.tipo.map_or_else(|| "Terminal sem tipo definido".to_string(), |t| t.to_string());
        let mut col = column![text(titulo).size(40).font(NEGRITO)].spacing(12).align_x(Center);
        if self.tipo.is_none() {
            col = col.push(
                text("Defina o tipo deste terminal na aba Configurações.").size(16).style(text::warning),
            );
        }
        let conexao = if self.conectado {
            text(format!("Conectado ao servidor {}", self.servidor)).size(15).style(text::success)
        } else {
            text(format!("Sem conexão com {} — tentando de novo...", self.servidor)).size(15).style(text::danger)
        };
        col = col.push(conexao);
        if let (false, Some(e)) = (self.conectado, &self.erro_conexao) {
            col = col.push(text(e.as_str()).size(12).style(text::secondary));
        }
        let topo = container(col).padding(24).width(Fill).center_x(Fill).style(container::rounded_box);
        if !self.usa_balanca() {
            // Injeção: status e tag RFID no 1/3 da esquerda, produção nos 2/3 da direita.
            let lateral = column![topo, self.view_rfid()].spacing(16);
            return row![
                scrollable(lateral).spacing(8).width(FillPortion(1)).height(Fill),
                scrollable(self.view_producao()).spacing(8).width(FillPortion(2)).height(Fill),
            ]
            .spacing(16)
            .into();
        }
        if !self.tipo.is_some_and(TipoTerminal::usa_injetora) {
            let corpo = column![topo, row![self.view_peso(), self.view_dados_balanca()].spacing(16)].spacing(16);
            return scrollable(corpo).spacing(8).into();
        }
        // Produção da injetora em 2/3 da largura; o resto empilhado no 1/3 da esquerda.
        // Cada lado rola sozinho.
        let lateral = column![topo, self.view_peso(), self.view_dados_balanca()].spacing(16);
        row![
            scrollable(lateral).spacing(8).width(FillPortion(1)).height(Fill),
            scrollable(self.view_producao()).spacing(8).width(FillPortion(2)).height(Fill),
        ]
        .spacing(16)
        .into()
    }

    /// Código da última tag lida no leitor RFID e as anteriores.
    fn view_rfid(&self) -> Element<'_, Message> {
        let r = &self.rfid;
        let leitor = rfid::leitor();
        let (estado, estilo): (String, EstiloTexto) = match (&r.erro, r.conectado) {
            (Some(e), _) => (format!("Leitor RFID: {e}"), text::danger),
            (None, Some(true)) => (format!("Leitor conectado ({leitor})"), text::success),
            (None, Some(false)) => (format!("Leitor não encontrado ({leitor}). Ligue-o em qualquer porta USB."), text::danger),
            (None, None) => ("Procurando o leitor...".into(), text::secondary),
        };
        let atual = match r.tags.front() {
            Some(l) => {
                let mut c = column![].spacing(4).align_x(Center);
                match &l.dono {
                    Dono::Buscando => c = c.push(text("Buscando operador...").size(24).style(text::secondary)),
                    Dono::Achado(o) => {
                        c = c.push(text(o.nome.as_str()).size(32).font(NEGRITO).align_x(Horizontal::Center));
                        c = c.push(text(format!("CPF {}", operador::cpf(&o.cpf))).size(16));
                        if !o.ativo {
                            c = c.push(text("Funcionário desligado").size(14).style(text::warning));
                        }
                    }
                    Dono::NaoRegistrada => {
                        c = c.push(text("Tag não registrada").size(32).font(NEGRITO).style(text::danger));
                        c = c.push(text(format!("Tag {}", l.tag)).size(14).font(Font::MONOSPACE).style(text::secondary));
                    }
                    Dono::Erro(e) => {
                        c = c.push(text("Não consegui identificar a tag").size(22).font(NEGRITO).style(text::danger));
                        c = c.push(text(format!("Tag {}", l.tag)).size(14).font(Font::MONOSPACE).style(text::secondary));
                        c = c.push(text(e.as_str()).size(12).style(text::secondary));
                    }
                }
                c.push(text(format!("Lida em {}", l.quando.replacen(' ', " às ", 1))).size(13).style(text::secondary))
            }
            None => column![text("Nenhuma tag lida").size(20).style(text::secondary)].align_x(Center),
        };
        let mut col = column![
            row![
                text("Operador Ativo").size(18).font(NEGRITO),
                space::horizontal(),
                text(format!("{} leituras", r.total)).size(12).style(text::secondary),
            ]
            .align_y(Center),
            container(atual).width(Fill).center_x(Fill).padding([20, 0]),
            text(estado).size(13).style(estilo),
        ]
        .spacing(8);
        if r.tags.len() > 1 {
            col = col.push(text("Anteriores").size(13).font(NEGRITO));
            for l in r.tags.iter().skip(1) {
                let quem: Element<'_, Message> = match &l.dono {
                    Dono::Achado(o) => text(o.nome.as_str()).size(13).into(),
                    Dono::NaoRegistrada => {
                        text(format!("Tag não registrada ({})", l.tag)).size(13).style(text::danger).into()
                    }
                    Dono::Buscando | Dono::Erro(_) => text(l.tag.as_str()).size(13).font(Font::MONOSPACE).into(),
                };
                col = col.push(row![quem, space::horizontal(), text(l.quando.as_str()).size(12).style(text::secondary)]);
            }
        }
        container(col).padding(20).width(Fill).style(container::rounded_box).into()
    }

    /// Injetora (escolha ou a do terminal) e o que está sendo produzido nela.
    fn view_producao(&self) -> Element<'_, Message> {
        let escolha: Element<'_, Message> = if self.tipo == Some(TipoTerminal::Pesagem) {
            pick_list(self.maquinas.as_slice(), self.injetora.clone(), Message::Injetora)
                .placeholder(if self.maquinas.is_empty() { "Nenhuma injetora carregada" } else { "Escolha a injetora" })
                .text_size(16)
                .padding([8, 12])
                .into()
        } else {
            let nome = self.injetora.as_deref().unwrap_or("Não definida");
            text(nome).size(18).font(NEGRITO).into()
        };
        let estado: Element<'_, Message> = match (&self.erro_producao, self.carregando) {
            (_, true) => text("Buscando no servidor...").size(13).style(text::secondary).into(),
            (Some(e), false) => text(format!("Não consegui buscar: {e}")).size(13).style(text::danger).into(),
            (None, false) => space().into(),
        };
        let cabecalho = row![
            text("Produção na injetora").size(18).font(NEGRITO),
            escolha,
            estado,
            space::horizontal(),
            button(text("Atualizar").size(13))
                .padding([4, 12])
                .style(button::secondary)
                .on_press_maybe((!self.carregando).then_some(Message::AtualizarProducao)),
        ]
        .spacing(12)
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
            let mut titulo = row![text(format!("OP {}", op.codigo)).size(17).font(NEGRITO)].spacing(10).align_y(Center);
            if !op.dt_entrega.is_empty() {
                titulo = titulo.push(text(format!("Entrega {}", producao::data(&op.dt_entrega))).size(13).style(text::secondary));
            }
            let mut c = column![titulo, text(op.cartao.as_str()).size(12).style(text::secondary)].spacing(10);
            for l in &op.itens {
                c = c.push(view_linha(l));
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
            text("Peso").size(18).font(NEGRITO),
            container(text(peso).size(72).font(NEGRITO)).width(Fill).center_x(Fill).padding([24, 0]),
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
                text("Dados recebidos da balança").size(18).font(NEGRITO),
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
            col = col.push(text("Últimos bytes crus (hex)").size(13).font(NEGRITO));
            col = col.push(mono(balanca::hex(&crus)));
            col = col.push(text("Últimos quadros (texto  ·  hex)").size(13).font(NEGRITO));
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
        let sem_senha = config::senha_config().is_none();
        let mut col = column![
            text("Configurações protegidas").size(20).font(NEGRITO),
            text("Digite a senha para continuar.").size(14).style(text::secondary),
            row![
                text_input("Senha", &self.senha)
                    .id(ID_SENHA)
                    .secure(true)
                    .on_input(Message::Senha)
                    .on_submit(Message::Desbloquear)
                    .padding(10)
                    .width(Fill),
                button(text("Entrar")).padding([10, 18]).style(button::primary).on_press(Message::Desbloquear),
            ]
            .spacing(8)
            .align_y(Center),
        ]
        .spacing(12)
        .width(420);
        if sem_senha {
            col = col.push(
                text("Atenção: SENHA_CONFIG não está definida no .env; a aba fica bloqueada.").size(13).style(text::warning),
            );
        }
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
            text("Tipo de terminal").size(18).font(NEGRITO),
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
            text("Servidor").size(18).font(NEGRITO),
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
            text("Balança").size(18).font(NEGRITO),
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
                text("Injetora").size(18).font(NEGRITO),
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
        scrollable(col.push(cartao(servidor)).push(rodape)).spacing(8).into()
    }
}

/// Rótulo pequeno em cima e valor em destaque.
fn dado<'a>(rotulo: &'a str, valor: String) -> Column<'a, Message> {
    column![text(rotulo).size(11).style(text::secondary), text(valor).size(17).font(NEGRITO)].spacing(2)
}

/// Um produto da OP: peso, pedido, feito parcial, tempo e a tabela de insumos.
fn view_linha(l: &Linha) -> Element<'_, Message> {
    let n = producao::numero;
    let nome = if l.codigo_proprio.is_empty() { l.descricao.clone() } else { format!("{} · {}", l.codigo_proprio, l.descricao) };
    let peso = |kg: f64, casas| if l.peso_un > 0.0 { format!("{} kg", n(kg, casas)) } else { "sem peso".into() };
    let pct = if l.quant > 0.0 { format!(" ({:.0}%)", 100.0 * l.feito / l.quant) } else { String::new() };
    let mut dados = row![
        dado("Peso/pç", peso(l.peso_un, 4)),
        dado("Peso total", peso(l.peso_total(), 3)),
        dado("Pedido total", format!("{} pç", n(l.quant, 3))),
        dado("Feito parcial", format!("{} pç{pct}", n(l.feito, 3))),
        dado("Falta", format!("{} pç", n(l.falta(), 3))),
    ]
    .spacing(28);
    if l.tem_mo() {
        dados = dados.push(dado("Tempo total", producao::duracao(l.horas_total())));
        dados = dados.push(dado("Tempo restante", producao::duracao(l.horas_restantes())));
    }

    let cab = |s: &'static str| text(s).size(12).font(NEGRITO);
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
    let insumos: Element<'_, Message> = if l.insumos.is_empty() {
        text("Produto sem insumos na composição da OP.").size(13).style(text::warning).into()
    } else {
        table(colunas, l.insumos.iter()).padding_x(8).padding_y(4).width(Fill).into()
    };
    column![text(nome).size(15).font(NEGRITO), dados, insumos].spacing(8).into()
}
