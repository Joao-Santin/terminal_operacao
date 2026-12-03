//! Leitor de tags RFID USB que se apresenta como teclado (digita o código da
//! tag e, em geral, um Enter).
//!
//! Para funcionar em qualquer porta USB e não confundir com o teclado comum,
//! as teclas são lidas pelo Raw Input do Windows, que diz de qual dispositivo
//! veio cada tecla: só valem as do dispositivo cujo identificador contém
//! `RFID_LEITOR` (padrão `VID_FFFF&PID_0035`). A leitura fica numa thread com
//! uma janela invisível e funciona mesmo com o programa fora de foco.
//!
//! Atenção: o leitor continua sendo um teclado para o Windows, então o código
//! também é "digitado" onde estiver o cursor (por isso a tela inicial da
//! Injeção não tem campo de texto).

use std::time::{Duration, Instant};

use futures::channel::mpsc;

/// Identificador USB do leitor usado quando `RFID_LEITOR` não está definida.
pub const LEITOR_PADRAO: &str = "VID_FFFF&PID_0035";
/// Sem Enter: a tag termina quando o leitor para de digitar por esse tempo.
const PAUSA_FIM: Duration = Duration::from_millis(250);

#[derive(Debug, Clone)]
pub enum Evento {
    /// O leitor está (ou não) ligado em alguma porta USB.
    Leitor(bool),
    Tag(String),
    /// A leitura não pôde começar.
    Erro(String),
}

/// Trecho do identificador USB do leitor: `RFID_LEITOR` ou o padrão.
pub fn leitor() -> String {
    std::env::var("RFID_LEITOR")
        .ok()
        .map(|s| s.trim().to_uppercase())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| LEITOR_PADRAO.into())
}

/// Fluxo de eventos do leitor para a `Subscription` da interface
/// (`Subscription::run_with` pede `fn(&String)`).
#[allow(clippy::ptr_arg)]
pub fn fluxo(leitor: &String) -> mpsc::UnboundedReceiver<Evento> {
    let leitor = leitor.clone();
    let (tx, rx) = mpsc::unbounded();
    std::thread::spawn(move || {
        if let Err(e) = windows::ler(leitor, tx.clone()) {
            let _ = tx.unbounded_send(Evento::Erro(e));
        }
    });
    rx
}

// ================================================ teclas → código ===

/// Junta as teclas do leitor no código da tag.
#[derive(Debug, Default)]
pub struct Montador {
    pendente: String,
    ultima: Option<Instant>,
}

const VK_RETURN: u16 = 0x0D;

impl Montador {
    /// Tecla apertada (`vk` = virtual-key do Windows). Devolve a tag quando ela fecha (Enter).
    pub fn tecla(&mut self, vk: u16, agora: Instant) -> Option<String> {
        // Sobra de uma leitura que não terminou: começa de novo.
        if self.ultima.is_some_and(|t| agora.duration_since(t) > PAUSA_FIM * 4) {
            self.pendente.clear();
        }
        self.ultima = Some(agora);
        let c = match vk {
            VK_RETURN => return self.fechar(),
            0x30..=0x39 => char::from(b'0' + (vk - 0x30) as u8),
            0x60..=0x69 => char::from(b'0' + (vk - 0x60) as u8), // teclado numérico
            0x41..=0x5A => char::from(b'A' + (vk - 0x41) as u8),
            _ => return None,
        };
        self.pendente.push(c);
        None
    }

    /// Chamado de tempos em tempos: fecha a tag de leitor que não manda Enter.
    pub fn expirou(&mut self, agora: Instant) -> Option<String> {
        match self.ultima {
            Some(t) if !self.pendente.is_empty() && agora.duration_since(t) >= PAUSA_FIM => self.fechar(),
            _ => None,
        }
    }

    fn fechar(&mut self) -> Option<String> {
        let tag = std::mem::take(&mut self.pendente);
        (!tag.is_empty()).then_some(tag)
    }
}

// ======================================================== Windows ===

#[cfg(windows)]
mod windows {
    use std::{cell::RefCell, collections::HashMap, time::Instant};

    use futures::channel::mpsc::UnboundedSender;
    use windows_sys::Win32::{
        Foundation::{HANDLE, HWND, LPARAM, LRESULT, WPARAM},
        System::LibraryLoader::GetModuleHandleW,
        UI::{
            Input::{
                GetRawInputData, GetRawInputDeviceInfoW, GetRawInputDeviceList, HRAWINPUT, RAWINPUT, RAWINPUTDEVICE,
                RAWINPUTDEVICELIST, RAWINPUTHEADER, RID_INPUT, RIDEV_DEVNOTIFY, RIDEV_INPUTSINK, RIDI_DEVICENAME,
                RIM_TYPEKEYBOARD, RegisterRawInputDevices,
            },
            WindowsAndMessaging::{
                CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW, HWND_MESSAGE, MSG,
                PostQuitMessage, RI_KEY_BREAK, RegisterClassW, SetTimer, WM_INPUT, WM_INPUT_DEVICE_CHANGE, WM_TIMER,
                WNDCLASSW,
            },
        },
    };

    use super::{Evento, Montador};

    /// Uso HID "Generic Desktop / Keyboard".
    const PAGINA_GENERICA: u16 = 0x01;
    const USO_TECLADO: u16 = 0x06;
    const TIMER_MS: u32 = 100;

    struct Estado {
        tx: UnboundedSender<Evento>,
        leitor: String,
        /// Dispositivo de Raw Input → é o leitor?
        eh_leitor: HashMap<HANDLE, bool>,
        montador: Montador,
        conectado: Option<bool>,
    }

    thread_local! {
        static ESTADO: RefCell<Option<Estado>> = const { RefCell::new(None) };
    }

    fn largo(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(Some(0)).collect()
    }

    /// Nome do dispositivo de Raw Input, ex.: `\\?\HID#VID_FFFF&PID_0035&MI_00#...`.
    fn nome(dispositivo: HANDLE) -> Option<String> {
        let mut tamanho = 0u32;
        // SAFETY: só pede o tamanho (em caracteres) do nome.
        unsafe { GetRawInputDeviceInfoW(dispositivo, RIDI_DEVICENAME, std::ptr::null_mut(), &mut tamanho) };
        if tamanho == 0 {
            return None;
        }
        let mut buf = vec![0u16; tamanho as usize];
        // SAFETY: `buf` tem `tamanho` caracteres.
        let n = unsafe { GetRawInputDeviceInfoW(dispositivo, RIDI_DEVICENAME, buf.as_mut_ptr().cast(), &mut tamanho) };
        if n == 0 || n == u32::MAX {
            return None;
        }
        Some(String::from_utf16_lossy(&buf[..n as usize]).trim_end_matches('\0').to_uppercase())
    }

    /// Algum teclado ligado agora é o leitor?
    fn leitor_presente(leitor: &str) -> bool {
        let tam = size_of::<RAWINPUTDEVICELIST>() as u32;
        let mut n = 0u32;
        // SAFETY: só pede a quantidade.
        unsafe { GetRawInputDeviceList(std::ptr::null_mut(), &mut n, tam) };
        let mut lista = vec![RAWINPUTDEVICELIST { hDevice: std::ptr::null_mut(), dwType: 0 }; n as usize];
        // SAFETY: `lista` tem `n` itens.
        let lidos = unsafe { GetRawInputDeviceList(lista.as_mut_ptr(), &mut n, tam) };
        if lidos == u32::MAX {
            return false;
        }
        lista
            .iter()
            .take(lidos as usize)
            .filter(|d| d.dwType == RIM_TYPEKEYBOARD)
            .any(|d| nome(d.hDevice).is_some_and(|n| n.contains(leitor)))
    }

    fn com_estado(f: impl FnOnce(&mut Estado)) {
        ESTADO.with_borrow_mut(|e| {
            if let Some(e) = e.as_mut() {
                f(e)
            }
        });
    }

    fn atualizar_presenca(e: &mut Estado) {
        e.eh_leitor.clear();
        let agora = leitor_presente(&e.leitor);
        if e.conectado != Some(agora) {
            e.conectado = Some(agora);
            let _ = e.tx.unbounded_send(Evento::Leitor(agora));
        }
    }

    fn entrada(lparam: LPARAM) {
        let mut raw = RAWINPUT::default();
        let mut tamanho = size_of::<RAWINPUT>() as u32;
        // SAFETY: `raw` tem espaço para uma entrada de teclado (a maior que pedimos).
        let n = unsafe {
            GetRawInputData(
                lparam as HRAWINPUT,
                RID_INPUT,
                (&raw mut raw).cast(),
                &mut tamanho,
                size_of::<RAWINPUTHEADER>() as u32,
            )
        };
        if n == u32::MAX || raw.header.dwType != RIM_TYPEKEYBOARD {
            return;
        }
        // SAFETY: o tipo é teclado, então o union guarda `keyboard`.
        let teclado = unsafe { raw.data.keyboard };
        let dispositivo = raw.header.hDevice;
        com_estado(|e| {
            let leitor = &e.leitor;
            let eh = *e.eh_leitor.entry(dispositivo).or_insert_with(|| nome(dispositivo).is_some_and(|n| n.contains(leitor)));
            if !eh || u32::from(teclado.Flags) & RI_KEY_BREAK != 0 {
                return;
            }
            if let Some(tag) = e.montador.tecla(teclado.VKey, Instant::now()) {
                let _ = e.tx.unbounded_send(Evento::Tag(tag));
            }
        });
    }

    unsafe extern "system" fn janela(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        match msg {
            WM_INPUT => entrada(lparam),
            WM_INPUT_DEVICE_CHANGE => com_estado(atualizar_presenca),
            WM_TIMER => com_estado(|e| {
                if e.tx.is_closed() {
                    // A interface soltou o fluxo (mudou o tipo do terminal, fechou...).
                    // SAFETY: encerra o laço de mensagens desta thread.
                    unsafe { PostQuitMessage(0) };
                } else if let Some(tag) = e.montador.expirou(Instant::now()) {
                    let _ = e.tx.unbounded_send(Evento::Tag(tag));
                }
            }),
            _ => {}
        }
        // SAFETY: tratamento padrão (no WM_INPUT, também libera a entrada).
        unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
    }

    /// Cria a janela invisível, registra o teclado no Raw Input e roda o laço de
    /// mensagens até a interface soltar o fluxo.
    pub fn ler(leitor: String, tx: UnboundedSender<Evento>) -> Result<(), String> {
        let classe = largo("terminal_operacao_rfid");
        // SAFETY: chamadas Win32 com ponteiros válidos durante a função.
        unsafe {
            let instancia = GetModuleHandleW(std::ptr::null());
            let wc = WNDCLASSW { lpfnWndProc: Some(janela), hInstance: instancia, lpszClassName: classe.as_ptr(), ..std::mem::zeroed() };
            // Já registrada (fluxo anterior nesta execução) também serve.
            RegisterClassW(&wc);
            let hwnd = CreateWindowExW(
                0,
                classe.as_ptr(),
                classe.as_ptr(),
                0,
                0,
                0,
                0,
                0,
                HWND_MESSAGE,
                std::ptr::null_mut(),
                instancia,
                std::ptr::null(),
            );
            if hwnd.is_null() {
                return Err("não consegui criar a janela de leitura do RFID".into());
            }
            ESTADO.set(Some(Estado { tx, leitor, eh_leitor: HashMap::new(), montador: Montador::default(), conectado: None }));
            // Raw Input de teclado vale para o programa todo; o iced não usa, então não atrapalha.
            let disp = RAWINPUTDEVICE {
                usUsagePage: PAGINA_GENERICA,
                usUsage: USO_TECLADO,
                dwFlags: RIDEV_INPUTSINK | RIDEV_DEVNOTIFY,
                hwndTarget: hwnd,
            };
            if RegisterRawInputDevices(&disp, 1, size_of::<RAWINPUTDEVICE>() as u32) == 0 {
                DestroyWindow(hwnd);
                ESTADO.set(None);
                return Err("o Windows recusou o registro do leitor (Raw Input)".into());
            }
            com_estado(atualizar_presenca);
            SetTimer(hwnd, 1, TIMER_MS, None);
            let mut msg: MSG = std::mem::zeroed();
            while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
                DispatchMessageW(&msg);
            }
            DestroyWindow(hwnd);
            ESTADO.set(None);
        }
        Ok(())
    }
}

#[cfg(not(windows))]
mod windows {
    pub fn ler(_: String, _: futures::channel::mpsc::UnboundedSender<super::Evento>) -> Result<(), String> {
        Err("leitor RFID só funciona no Windows".into())
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn junta_ate_o_enter() {
        let t = Instant::now();
        let mut m = Montador::default();
        for (i, vk) in [0x30u16, 0x39, 0x61, 0x41, 0x46].into_iter().enumerate() {
            assert_eq!(m.tecla(vk, t + Duration::from_millis(i as u64 * 5)), None);
        }
        assert_eq!(m.tecla(0x10, t), None, "shift não conta");
        assert_eq!(m.tecla(VK_RETURN, t + Duration::from_millis(30)).as_deref(), Some("091AF"));
        assert_eq!(m.tecla(VK_RETURN, t + Duration::from_millis(40)), None, "Enter sozinho não é tag");
    }

    #[test]
    fn sem_enter_fecha_na_pausa_e_descarta_sobra_velha() {
        let t = Instant::now();
        let mut m = Montador::default();
        m.tecla(0x31, t);
        m.tecla(0x32, t + Duration::from_millis(10));
        assert_eq!(m.expirou(t + Duration::from_millis(100)), None);
        assert_eq!(m.expirou(t + Duration::from_millis(300)).as_deref(), Some("12"));

        m.tecla(0x33, t);
        m.tecla(0x34, t + Duration::from_secs(5));
        assert_eq!(m.tecla(VK_RETURN, t + Duration::from_secs(5)).as_deref(), Some("4"));
    }
}

