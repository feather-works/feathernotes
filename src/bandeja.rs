//! A pena na bandeja do sistema (Linux: StatusNotifierItem pelo D-Bus, que o KDE e a extensão
//! AppIndicator do GNOME mostram; Windows: Shell_NotifyIcon). Mostra que o FeatherNotes segue
//! aberto por causa dos post-its e dá o "Sair" sem abrir a janela.
use pelicano::futures::channel::mpsc::{unbounded, UnboundedSender};
#[cfg(target_os = "linux")]
use pelicano::futures::{stream, StreamExt};
use pelicano::futures::Stream;
#[cfg(windows)]
pub use windows::iniciar;

/// O que se escolheu no menu da pena.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Acao {
    Mostrar,
    NovoPostIt,
    PostIts,
    Sair,
}

#[cfg(target_os = "linux")]
struct Bandeja {
    envia: UnboundedSender<Acao>,
}

#[cfg(target_os = "linux")]
impl ksni::Tray for Bandeja {
    fn id(&self) -> String {
        "feathernotes".into()
    }

    fn title(&self) -> String {
        "FeatherNotes".into()
    }

    /// O ícone instalado (o .deb, ou o que o app põe em ~/.local/share/icons ao abrir).
    fn icon_name(&self) -> String {
        "feathernotes".into()
    }

    fn activate(&mut self, _x: i32, _y: i32) {
        let _ = self.envia.unbounded_send(Acao::Mostrar);
    }

    fn menu(&self) -> Vec<ksni::MenuItem<Self>> {
        use ksni::menu::StandardItem;
        let item = |rotulo: &str, acao: Acao| {
            StandardItem {
                label: rotulo.into(),
                activate: Box::new(move |b: &mut Self| {
                    let _ = b.envia.unbounded_send(acao);
                }),
                ..Default::default()
            }
            .into()
        };
        vec![item("Abrir o FeatherNotes", Acao::Mostrar), item("Novo post-it", Acao::NovoPostIt), item("Mostrar os post-its", Acao::PostIts), ksni::MenuItem::Separator, item("Sair", Acao::Sair)]
    }
}

/// Põe a pena na bandeja; as escolhas do menu chegam pelo fluxo. Sem bandeja no sistema (GNOME
/// sem a extensão), o fluxo fica vazio e nada muda.
#[cfg(target_os = "linux")]
pub fn iniciar() -> impl Stream<Item = Acao> + Send {
    use ksni::TrayMethods;
    let (envia, recebe) = unbounded();
    stream::once(async move { (Bandeja { envia }.spawn().await.ok(), recebe) }).flat_map(|(alca, recebe)| {
        // A alça vive junto do fluxo: soltá-la tiraria a pena da bandeja.
        recebe.map(move |a| {
            let _ = &alca;
            a
        })
    })
}

/// Windows: uma janela só de mensagens numa thread própria recebe os cliques no ícone
/// (Shell_NotifyIcon); o clique esquerdo abre o app e o direito mostra o menu.
#[cfg(windows)]
mod windows {
    use super::{unbounded, Acao, Stream, UnboundedSender};
    use std::sync::OnceLock;
    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::Shell::{Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW};
    use windows_sys::Win32::UI::WindowsAndMessaging::*;

    const AVISO: u32 = WM_APP + 1;
    static ENVIA: OnceLock<UnboundedSender<Acao>> = OnceLock::new();
    /// "TaskbarCreated": o Explorer reiniciou e a bandeja voltou vazia; o ícone entra de novo.
    static RECRIADA: OnceLock<u32> = OnceLock::new();

    fn w(s: &str) -> Vec<u16> {
        s.encode_utf16().chain([0]).collect()
    }

    fn dados(janela: HWND) -> NOTIFYICONDATAW {
        // SAFETY: estrutura C de dados simples; zerada é válida.
        let mut d: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
        d.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
        d.hWnd = janela;
        d.uID = 1;
        d
    }

    unsafe fn por_icone(janela: HWND) {
        let mut d = dados(janela);
        d.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
        d.uCallbackMessage = AVISO;
        // O ícone 1 do .exe (o build.rs põe a pena nele).
        d.hIcon = LoadIconW(GetModuleHandleW(std::ptr::null()), 1 as _);
        for (k, c) in "FeatherNotes".encode_utf16().enumerate() {
            d.szTip[k] = c;
        }
        Shell_NotifyIconW(NIM_ADD, &d);
    }

    unsafe fn menu(janela: HWND) {
        let m = CreatePopupMenu();
        let itens = [(1, "Abrir o FeatherNotes"), (2, "Novo post-it"), (3, "Mostrar os post-its"), (0, ""), (4, "Sair")];
        for (id, rotulo) in itens {
            if id == 0 {
                AppendMenuW(m, MF_SEPARATOR, 0, std::ptr::null());
            } else {
                AppendMenuW(m, MF_STRING, id, w(rotulo).as_ptr());
            }
        }
        let mut p = POINT { x: 0, y: 0 };
        GetCursorPos(&mut p);
        // Sem isso o menu não fecha ao clicar fora (documentado no TrackPopupMenu).
        SetForegroundWindow(janela);
        let escolha = TrackPopupMenu(m, TPM_RETURNCMD | TPM_RIGHTBUTTON, p.x, p.y, 0, janela, std::ptr::null());
        DestroyMenu(m);
        let acao = match escolha {
            1 => Acao::Mostrar,
            2 => Acao::NovoPostIt,
            3 => Acao::PostIts,
            4 => Acao::Sair,
            _ => return,
        };
        enviar(acao);
    }

    fn enviar(a: Acao) {
        if let Some(e) = ENVIA.get() {
            let _ = e.unbounded_send(a);
        }
    }

    unsafe extern "system" fn tratar(janela: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
        match msg {
            AVISO => match lp as u32 {
                WM_LBUTTONUP => enviar(Acao::Mostrar),
                WM_RBUTTONUP => menu(janela),
                _ => {}
            },
            _ if RECRIADA.get() == Some(&msg) => por_icone(janela),
            _ => return DefWindowProcW(janela, msg, wp, lp),
        }
        0
    }

    pub fn iniciar() -> impl Stream<Item = Acao> + Send {
        let (envia, recebe) = unbounded();
        if ENVIA.set(envia).is_ok() {
            std::thread::spawn(|| unsafe {
                // SAFETY: a janela e o ícone são desta thread e só ela usa; o laço é o dela.
                let _ = RECRIADA.set(RegisterWindowMessageW(w("TaskbarCreated").as_ptr()));
                let classe = w("FeatherNotesBandeja");
                let mut wc: WNDCLASSW = std::mem::zeroed();
                wc.lpfnWndProc = Some(tratar);
                wc.hInstance = GetModuleHandleW(std::ptr::null());
                wc.lpszClassName = classe.as_ptr();
                RegisterClassW(&wc);
                // Janela comum e invisível (não HWND_MESSAGE): só as de topo recebem o "TaskbarCreated".
                let janela = CreateWindowExW(0, classe.as_ptr(), classe.as_ptr(), 0, 0, 0, 0, 0, std::ptr::null_mut(), std::ptr::null_mut(), wc.hInstance, std::ptr::null());
                if janela.is_null() {
                    return;
                }
                por_icone(janela);
                let mut msg: MSG = std::mem::zeroed();
                while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
                Shell_NotifyIconW(NIM_DELETE, &dados(janela));
            });
        }
        // O ícone sai junto com o processo; o fluxo só repassa as escolhas.
        recebe
    }
}
