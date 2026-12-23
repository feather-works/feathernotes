#![cfg_attr(windows, windows_subsystem = "windows")]
//! FeatherNotes: bloco de notas simples da suíte FeatherWorks. Abas, localizar e substituir,
//! e uma sessão que volta como estava (com o que não foi salvo) quando o app abre de novo.
mod alfabeto;
mod arquivo;
#[cfg(any(target_os = "linux", windows))]
mod bandeja;
#[cfg(windows)]
mod atalho_windows;
#[cfg(windows)]
mod cantos;
mod codificacao;
mod consumo;
mod hora;
mod instancia;
mod json;
mod opiniao;
mod transformar;

use arquivo::{AbaSalva, Fonte, PostItSalvo, Preferencias, Tema};
use codificacao::Cod;
use pelicano::column;
use pelicano::*;
use std::path::PathBuf;
use std::time::Duration;

// No Windows a janela não é transparente (pelicano): o fundo do tema é opaco e o canto vem
// de recortar a janela (cantos.rs, Windows 10) ou do DWM (Windows 11).
const RAIO_JANELA: f32 = 10.0;
const ALTURA_BARRA: f32 = 44.0;
/// Abaixo desta largura a janela fica compacta: sem o nome do app e sem os números das linhas.
const LARGURA_COMPACTA: f32 = 560.0;
const TAMANHO_JANELA: Size = Size::new(980.0, 680.0);
const SEM_TITULO: &str = "Sem título.txt";
const TAMANHO_PADRAO: f32 = 15.0;
/// Filtros dos diálogos Abrir e Salvar como (grava tudo como texto, sem perda). Os mesmos
/// tipos vão no "Abrir com" do pacote/feathernotes.nsi e no MimeType= do .desktop.
const FORMATOS: &[(&str, &[&str])] = &[
    ("Texto", &["txt"]),
    ("Markdown", &["md", "markdown"]),
    ("JSON", &["json"]),
    ("Log", &["log"]),
    ("CSV", &["csv"]),
    ("Configuração", &["ini", "conf", "cfg"]),
];
/// A pena do FeatherNotes: azul.
const COR_APP: &str = "#2f7ae5";

/// Windows 10: o canto arredondado da janela `id` assim que ela abre (cantos.rs); o resto, nada.
fn recortar(id: WindowId) -> Option<Task<Msg>> {
    #[cfg(windows)]
    return Some(Task::done(Msg::Recortar(id)));
    #[cfg(not(windows))]
    {
        let _ = id;
        None
    }
}

/// A janela principal. `escondida`: o app começa em segundo plano (início com o sistema, atalho do post-it).
fn janela_principal(escondida: bool) -> Settings {
    Settings {
        title: "FeatherNotes".into(),
        size: TAMANHO_JANELA,
        min_size: Some(Size::new(420.0, 260.0)),
        // A barra de título é desenhada pelo app; os cantos arredondados pedem a janela transparente.
        decorations: false,
        transparent: true,
        blur: true,
        // Fechar passa pelo `Msg::Fechar`, que guarda a sessão antes.
        close_on_request: false,
        app_id: Some("feathernotes".into()),
        // O × fecha só a janela: os post-its continuam e o app segue até o "Sair".
        run_in_background: true,
        start_hidden: escondida,
        ..Default::default()
    }
}

fn main() -> Result<(), Error> {
    // `--postit`: o atalho do sistema; só abre um post-it (no que já está aberto, se houver).
    // `--version`: só diz a versão (antes de procurar o FeatherNotes aberto, que tomaria o pedido).
    if std::env::args().any(|a| a == "--version" || a == "-V") {
        println!("FeatherNotes {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    let postit = std::env::args().any(|a| a == "--postit");
    // `--fundo`: o início com o sistema; só os post-its que estavam abertos aparecem.
    let fundo = std::env::args().any(|a| a == "--fundo");
    // Os arquivos do "Abrir com" (o %F do .desktop).
    let arquivos: Vec<PathBuf> = std::env::args_os().skip(1).filter(|a| !a.to_string_lossy().starts_with("--")).filter_map(|a| std::path::absolute(a).ok()).collect();
    let pedido = if !arquivos.is_empty() {
        arquivos.iter().fold("abrirx".to_string(), |s, p| format!("{s}\0{}", instancia::caminho_em_hex(p)))
    } else if postit {
        "postit".into()
    } else {
        "mostrar".into()
    };
    let porta = match instancia::iniciar(&pedido) {
        instancia::Inicio::Entregue => return Ok(()),
        instancia::Inicio::Primeiro(l) => l,
    };
    run(janela_principal(fundo || postit), move || {
        let mut n = Notas::novo();
        // Aponta o início com o sistema para este executável, com o `--fundo` (aqui e não no
        // `novo`: os testes também criam o `Notas`).
        if n.inicio_sistema {
            let _ = arquivo::iniciar_com_sistema(true);
        }
        // Instalado pelo .deb (em /usr) o pacote já pôs no menu; a cópia do usuário ficaria para trás no `apt remove`.
        #[cfg(target_os = "linux")]
        if !std::env::current_exe().is_ok_and(|e| e.starts_with("/usr/")) {
            if let Err(e) = arquivo::registrar_no_sistema(&pena_svg()) {
                n.aviso = Some(format!("Não deu para pôr o FeatherNotes no menu de aplicativos: {e}"));
            }
        }
        #[cfg(target_os = "linux")]
        arquivo::tornar_padrao();
        let pedidos = porta.map(|(l, senha)| Task::run(instancia::pedidos(l, senha), Msg::Pedido));
        #[cfg(any(target_os = "linux", windows))]
        let pedidos = pedidos.into_iter().chain([Task::run(bandeja::iniciar(), |a| match a {
            bandeja::Acao::Mostrar => Msg::MostrarPrincipal,
            bandeja::Acao::NovoPostIt => Msg::NovoPostIt,
            bandeja::Acao::PostIts => Msg::MostrarPostIts,
            bandeja::Acao::Sair => Msg::Sair,
        })]);
        #[cfg(windows)]
        let pedidos = pedidos.into_iter().chain(n.atalho_postit.then(|| n.update(Msg::AtalhoPostIt(true))));
        // Só conta a abertura limpa (sem arquivo, segundo plano ou a configuração inicial): a pergunta não cobre nada nem perde a vez.
        if arquivos.is_empty() && !postit && !fundo && n.prefs.configurado {
            n.contar_abertura();
        }
        let novo = postit.then(|| Task::done(Msg::NovoPostIt));
        let abrir_arquivos = (!arquivos.is_empty()).then(|| Task::done(Msg::Abertos(arquivos)));
        // Os post-its que estavam abertos voltam junto.
        let abrir: Vec<usize> = (0..n.postits.len()).filter(|&i| n.postits[i].aberto).collect();
        let abertos: Vec<Task<Msg>> = abrir.into_iter().map(|i| n.abrir_postit(i)).collect();
        (n, Task::batch([Task::run(tique(Duration::from_secs(2)), |_| Msg::Medir), Task::run(tique(Duration::from_millis(500)), |_| Msg::Disco)].into_iter().chain(abertos).chain(pedidos).chain(novo).chain(abrir_arquivos).chain(recortar(WindowId::MAIN))))
    })
}

// ---------- Estado ----------

struct Aba {
    /// Fixo enquanto a aba existe: nomeia a cópia de recuperação e as respostas dos diálogos.
    id: u64,
    caminho: Option<PathBuf>,
    /// `None` até a aba ser aberta: na sessão as abas são só referências.
    conteudo: Option<Content>,
    /// A versão do conteúdo igual ao disco; `None` = veio da recuperação, nunca salvo.
    salvo: Option<u64>,
    /// A versão já copiada para a recuperação.
    copiado: u64,
    cod: Cod,
    /// A da sessão anterior, para a cópia de recuperação (o arquivo pode estar noutra).
    cod_salva: Option<Cod>,
    /// A quebra da primeira linha do arquivo (lida ao abrir) ou a escolhida para salvar.
    quebra: Quebra,
    /// Abriu com acentos quebrados ("JoÃ£o"): o rodapé oferece o conserto.
    acentos_quebrados: bool,
    /// O usuário escolheu a quebra de linha: ao salvar, todas as linhas passam a ela.
    converter: bool,
    /// Mostra o Markdown formatado (ligado sozinho em .md).
    markdown: bool,
    /// A barra do JSON (formatar, compactar, ordenar, validar). Ligada sozinha em .json.
    json: bool,
    /// Fechada (só na sessão): tem cópia de recuperação. Visto uma vez ao abrir o app, não a cada quadro.
    copia: bool,
    /// A data de modificação do arquivo quando foi lido ou salvo: outra diferente = mudou fora do app.
    modificado: Option<std::time::SystemTime>,
    /// O arquivo mudou no disco e a aba tem alterações: o rodapé oferece recarregar.
    mudou_fora: bool,
    /// Quantos bytes do arquivo o texto da aba tem: o que passar disso é log crescendo.
    tamanho: u64,
}

impl Aba {
    fn nova(id: u64, caminho: Option<PathBuf>) -> Self {
        let markdown = caminho.as_deref().is_some_and(eh_markdown);
        let json = caminho.as_deref().is_some_and(eh_json);
        Aba { id, caminho, conteudo: None, salvo: Some(0), copiado: 0, cod: Cod::Utf8, cod_salva: None, quebra: Quebra::Lf, acentos_quebrados: false, converter: false, markdown, json, copia: false, modificado: None, mudou_fora: false, tamanho: 0 }
    }
    fn nome(&self) -> String {
        self.caminho.as_ref().and_then(|p| p.file_name()).map_or(SEM_TITULO.into(), |n| n.to_string_lossy().into_owned())
    }
    /// Tem algo que o disco não tem. Fechada, só se ficou cópia de recuperação.
    fn alterada(&self) -> bool {
        match &self.conteudo {
            Some(c) => self.salvo != Some(c.version()),
            None => self.copia,
        }
    }
}

/// Uma nota solta numa janela própria. O texto vai para o disco sozinho (não há "salvar").
struct PostIt {
    /// Também o número da janela dele.
    id: u64,
    conteudo: Content,
    cor: usize,
    aberto: bool,
    fixo: bool,
    /// Onde a janela estava (fora do Wayland, que não conta nem deixa escolher).
    posicao: Option<Point>,
    /// Na lixeira (veja `PostItSalvo::excluido`).
    excluido: bool,
    /// O × num post-it com texto: a pergunta está à mostra.
    confirmar: bool,
    /// A versão já gravada.
    gravado: u64,
}

impl PostIt {
    /// A primeira linha com texto, sem os sinais de Markdown do começo (para a lista).
    fn resumo(&self) -> String {
        let t = self.conteudo.text();
        let primeira = t.lines().map(|l| l.trim_start_matches(['#', '-', '*', '>', ' ']).trim_start_matches("[ ] ").trim_start_matches("[x] ").replace("**", "")).find(|l| !l.trim().is_empty()).unwrap_or_default();
        if primeira.chars().count() > 34 { primeira.chars().take(32).collect::<String>() + "…" } else { primeira }
    }
}

/// (fundo, barra) de cada cor; o texto é sempre escuro, como no papel.
const CORES_POSTIT: [(&str, &str); 5] = [("#fff3a6", "#f7e47c"), ("#d4f5c9", "#b9eaa8"), ("#ffd6e0", "#ffbccd"), ("#d3e9ff", "#b5d9ff"), ("#e6dcff", "#d3c4ff")];
const TINTA_POSTIT: &str = "#3b3522";
/// O hexadecimal mostra só o começo: 4 MB já são 260 mil linhas.
const MAIOR_HEX: usize = 4 << 20;

#[derive(Default)]
struct Busca {
    termo: String,
    troca: String,
    maiusculas: bool,
    /// Só a palavra inteira: "id" não acha "width".
    palavra: bool,
    /// Ctrl+H: mostra a linha do "Substituir por".
    trocar: bool,
}

struct Notas {
    abas: Vec<Aba>,
    ativa: usize,
    proximo_id: u64,
    prefs: Preferencias,
    escuro: bool,
    menu: bool,
    busca: Option<Busca>,
    /// Os bytes da aba (pelo id) em hexadecimal, só para ler; some ao trocar de tipo.
    hex: Option<(u64, Content)>,
    /// Aba alterada esperando a resposta de "salvar antes de fechar?".
    confirmar: Option<u64>,
    /// A janela "Como está sendo usar" aberta.
    opiniao: Option<opiniao::Opiniao>,
    /// Recado na barra de status (erro ao salvar, "não encontrado"…).
    aviso: Option<String>,
    /// Já há uma cópia de recuperação marcada para daqui a pouco.
    copia_agendada: bool,
    largura: f32,
    altura: f32,
    /// A lista de codificações aberta; `true` = "Reabrir com" em vez de "Converter para".
    menu_cod: Option<bool>,
    /// O menu "Transformar a seleção" aberto (o clique na contagem da seleção, no rodapé).
    menu_selecao: bool,
    outras_cod: bool,
    /// "RAM 40 MB · CPU 0,1%" no rodapé, medido a cada 2 s.
    recursos: String,
    cpu_antes: Option<(u64, u64)>,
    /// A roda com Ctrl soma aqui até dar um passo de zoom (touchpad manda passos pequenos).
    zoom: std::cell::Cell<f32>,
    propriedades: bool,
    /// O número digitado em "Ir para a linha" (Ctrl+G), com o painel aberto.
    ir_para: Option<String>,
    /// Sobe a cada painel que abre ou fecha: o campo dele (ou o editor, ao fechar) pega a próxima tecla.
    foco: u64,
    /// ((aba, versão), quantos ocultos): contar o texto só quando ele muda.
    ocultos: Lembrado<usize>,
    /// ((aba, versão), palavras de link falso), também só quando o texto muda.
    suspeitas: Lembrado<Vec<alfabeto::Suspeita>>,
    /// ((aba, versão), [linhas, palavras, caracteres sem espaço, todos]) do painel de propriedades.
    estatisticas: Lembrado<[usize; 4]>,
    /// ((aba, versão), o erro do JSON ou `None` se válido), só com a barra do JSON.
    erro_json: Lembrado<Option<json::Erro>>,
    /// (palavras, caracteres) da seleção pela chave ((aba, versão), tamanho, cursor): um Ctrl+A num log grande não é recontado a cada quadro.
    contagem_selecao: Lembrado<(usize, usize), ((u64, u64), usize, (usize, usize))>,
    postits: Vec<PostIt>,
    /// A lista de post-its à direita (no lugar das propriedades).
    painel_postits: bool,
    /// Abre junto com o sistema (lido uma vez: no Windows perguntar custa um processo).
    inicio_sistema: bool,
    /// O atalho do sistema que cria post-it está posto (só GNOME).
    atalho_postit: bool,
    /// Os arquivos das abas fechadas, a última no fim: o Ctrl+Shift+T reabre.
    fechadas: Vec<PathBuf>,
}

#[derive(Debug, Clone)]
enum Msg {
    Mudou,
    /// Nada a fazer (resposta de uma tarefa que só age na janela).
    #[cfg(windows)]
    Nenhum,
    /// Windows 10: recortar o canto arredondado da janela depois de mudar de tamanho.
    #[cfg(windows)]
    Recortar(WindowId),
    Tamanho(Size),
    MenuCod(Option<bool>),
    OutrasCod,
    MenuSelecao,
    /// Troca a seleção por ela transformada: (como, decodificar).
    Transformar(transformar::Jeito, bool),
    Reabrir(Cod),
    Detectar,
    ConsertarAcentos,
    Medir,
    /// Meio segundo: o arquivo da aba mudou no disco (log ao vivo)?
    Disco,
    Fonte_(Fonte),
    Propriedades,
    Atualizar,
    Opiniao(opiniao::Msg),
    IrPara,
    Linha(String),
    IrParaLinha,
    Invisiveis,
    Markdown(bool),
    Json(bool),
    /// Reescreve o JSON da aba: (compacto, ordenar as chaves).
    ArrumarJson(bool, bool),
    /// Leva o cursor à linha (o erro do JSON).
    IrALinha(usize),
    Formatar(Formato),
    ProximoOculto,
    ProximaSuspeita,
    AbrirLink(String),
    Codificacao(Cod),
    QuebraLinha(Quebra),
    AbrirPasta,
    Descartar,
    TelaCheia,
    Copiar,
    Aba(usize),
    ProximaAba,
    Nova,
    FecharAba(u64),
    Confirmar(Resposta),
    Abrir,
    Abertos(Vec<PathBuf>),
    Salvar,
    SalvarComo,
    SalvarEm(u64, Option<PathBuf>, bool),
    Menu,
    FecharMenu,
    Fonte(f32),
    Quebra,
    Tema(Tema),
    /// `true` (Ctrl+H) abre com o "Substituir por".
    Localizar(bool),
    Termo(String),
    Troca(String),
    Maiusculas,
    Palavra,
    /// Alt+↓ (`true`) ou Alt+↑: a linha do cursor (ou as da seleção) troca de lugar com a vizinha.
    MoverLinha(bool),
    DuplicarLinha,
    /// Mostra (ou esconde) os bytes da aba em hexadecimal.
    Hex(bool),
    Proximo,
    /// Shift+F3: a ocorrência de antes do cursor.
    Anterior,
    Substituir,
    SubstituirTudo,
    Esc,
    Arrastar,
    Puxar(ResizeDirection),
    Minimizar,
    Maximizar,
    Fechar,
    NovoPostIt,
    /// Shift+Ctrl+N na janela principal: o post-it já vem com o texto selecionado.
    PostItDaSelecao,
    /// Ctrl+Shift+T: reabre a última aba fechada.
    ReabrirFechada,
    /// F5: a data e a hora no cursor.
    DataHora,
    MostrarPostIts,
    /// Abrir ao iniciar o sistema; vem da configuração inicial ou do menu.
    IniciarComSistema(bool),
    AtalhoPostIt(bool),
    /// O "Pronto" da configuração inicial.
    Configurado,
    /// De outro FeatherNotes que abriu: "postit" ou "mostrar".
    Pedido(String),
    PostItMudou,
    PostItCor(u64),
    PostItFixar(u64),
    PostItArrastar(u64),
    PostItPuxar(u64, ResizeDirection),
    /// O × do post-it: com texto, pergunta antes.
    PostItFechar(u64),
    /// A resposta: `None` = cancelar, `Some(false)` = fechar (fica guardado), `Some(true)` = excluir.
    PostItResposta(u64, Option<bool>),
    PostItMoveu(u64, Point),
    MostrarPrincipal,
    Sair,
    PainelPostIts,
    AbrirPostIt(u64),
    RestaurarPostIt(u64),
    /// Apagar de vez (só na lixeira).
    ApagarPostIt(u64),
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Quebra {
    Lf,
    Crlf,
    Cr,
}

impl Quebra {
    fn de(texto: &str) -> Quebra {
        match texto.find(['\r', '\n']).map(|i| &texto[i..]) {
            Some(t) if t.starts_with("\r\n") => Quebra::Crlf,
            Some(t) if t.starts_with('\r') => Quebra::Cr,
            _ => Quebra::Lf,
        }
    }
    fn nome(self) -> &'static str {
        match self {
            Quebra::Lf => "LF",
            Quebra::Crlf => "CRLF",
            Quebra::Cr => "CR",
        }
    }
    fn str(self) -> &'static str {
        match self {
            Quebra::Lf => "\n",
            Quebra::Crlf => "\r\n",
            Quebra::Cr => "\r",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Formato {
    Negrito,
    Italico,
    Tachado,
    Codigo,
    Link,
    Titulo(usize),
    Lista,
    Numerada,
    Tarefa,
    Tabela,
}

#[derive(Debug, Clone, Copy)]
enum Resposta {
    Salvar,
    Descartar,
    Cancelar,
}

impl Notas {
    fn novo() -> Self {
        let prefs = arquivo::ler_preferencias();
        let (ativa, salvas) = arquivo::ler_sessao();
        let mut abas: Vec<Aba> = salvas.into_iter().map(|AbaSalva { id, caminho, markdown, json, cod, quebra }| Aba { markdown: markdown || caminho.as_deref().is_some_and(eh_markdown), json: json || caminho.as_deref().is_some_and(eh_json), cod_salva: cod, quebra: quebra.unwrap_or(Quebra::Lf), converter: quebra.is_some(), copia: arquivo::recuperacao(id).exists(), ..Aba::nova(id, caminho) }).collect();
        let proximo_id = abas.iter().map(|a| a.id + 1).max().unwrap_or(1);
        if abas.is_empty() {
            abas.push(Aba::nova(proximo_id, None));
        }
        let escuro = escuro(prefs.tema);
        let atalho_windows = prefs.atalho;
        let mut n = Notas { ativa: ativa.min(abas.len() - 1), abas, proximo_id: proximo_id + 1, prefs, escuro, menu: false, busca: None, hex: None, confirmar: None, opiniao: None, aviso: None, copia_agendada: false, largura: TAMANHO_JANELA.width, altura: TAMANHO_JANELA.height, menu_cod: None, menu_selecao: false, outras_cod: false, recursos: String::new(), cpu_antes: None, zoom: Default::default(), propriedades: false, estatisticas: Default::default(), erro_json: Default::default(), contagem_selecao: Default::default(), ir_para: None, foco: 0, ocultos: Default::default(), suspeitas: Default::default(), postits: Vec::new(), painel_postits: false, inicio_sistema: arquivo::inicia_com_sistema(), atalho_postit: if cfg!(windows) { atalho_windows } else { cfg!(target_os = "linux") && arquivo::tem_atalho_postit() }, fechadas: Vec::new() };
        n.postits = arquivo::ler_postits().into_iter().map(|(PostItSalvo { id, cor, aberto, fixo, posicao, excluido }, texto)| PostIt { id, conteudo: Content::with_text(&texto), cor: cor % CORES_POSTIT.len(), aberto: aberto && !excluido, fixo, posicao, excluido, confirmar: false, gravado: 0 }).collect();
        n.carregar(n.ativa);
        n
    }

    /// Lê o texto da aba na primeira vez que ela aparece: a cópia de recuperação ou o arquivo.
    fn carregar(&mut self, i: usize) {
        if self.abas[i].conteudo.is_some() {
            return;
        }
        self.esquecer_contagens();
        let aba = &mut self.abas[i];
        let copia = arquivo::recuperacao(aba.id);
        let original = aba.caminho.as_deref().map(ler_arquivo);
        (aba.modificado, aba.mudou_fora, aba.tamanho) = (aba.caminho.as_deref().and_then(modificado_em), false, aba.caminho.as_deref().map_or(0, tamanho_em));
        let (texto, salvo) = if let Ok(bytes) = std::fs::read(&copia) {
            // A cópia é sempre UTF-8; a codificação para salvar vem do arquivo original.
            aba.cod = match (aba.cod_salva, &original) {
                (Some(c), _) => c,
                (None, Some(Ok(b))) => codificacao::detectar(b),
                _ => Cod::Utf8,
            };
            (String::from_utf8(bytes).unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).into_owned()), None)
        } else {
            match original {
                Some(Ok(bytes)) => {
                    aba.cod = codificacao::detectar(&bytes);
                    // UTF-8 sem BOM (o comum): o texto fica com os bytes lidos, sem copiar 50 MB de um log.
                    let (texto, ruim) = if aba.cod == Cod::Utf8 { (String::from_utf8(bytes).expect("detectar conferiu o UTF-8"), false) } else { aba.cod.ler(&bytes) };
                    if ruim {
                        self.aviso = Some(format!("Alguns bytes não fazem sentido em {}: viraram �", aba.cod.nome()));
                    }
                    (texto, Some(0))
                }
                Some(Err(e)) => {
                    self.aviso = Some(format!("Não abriu {}: {e}", aba.caminho.as_ref().expect("tem caminho").display()));
                    // Grande demais: a aba fica sem o arquivo, para o Salvar não gravar o vazio por cima dele.
                    if e.kind() == std::io::ErrorKind::FileTooLarge {
                        aba.caminho = None;
                    }
                    // Não alterada: o vazio não vai para a recuperação nem por cima do arquivo, e a próxima vez tenta de novo.
                    (String::new(), Some(0))
                }
                None => (String::new(), Some(0)),
            }
        };
        // A quebra escolhida (e ainda não salva) vale mais que a do texto.
        if !aba.converter {
            aba.quebra = Quebra::de(&texto);
        }
        aba.acentos_quebrados = codificacao::consertar_acentos(&texto).is_some();
        aba.conteudo = Some(Content::with_text(&texto));
        aba.salvo = salvo;
        aba.copiado = 0;
    }

    fn ativar(&mut self, i: usize) {
        self.ativa = i.min(self.abas.len() - 1);
        self.carregar(self.ativa);
    }

    /// As palavras da aba com letras disfarçadas (link falso), procuradas só quando o texto muda.
    fn suspeitas(&self) -> Vec<alfabeto::Suspeita> {
        let conteudo = self.conteudo();
        // Texto grande (log): varrer a cada tecla custa ~37 ms em 50 MB. Enquanto digita, fica a lista
        // anterior da aba; a nova sai na pausa de 2 s (quando a cópia de recuperação é gravada).
        if self.copia_agendada && conteudo.line_count() > 100_000 {
            if let Some(((id, _), v)) = &*self.suspeitas.borrow() {
                if *id == self.abas[self.ativa].id {
                    return v.clone();
                }
            }
        }
        // Só ASCII e acentos do latim: não há o que procurar, nem copia o texto.
        lembrar(&self.suspeitas, self.chave(), || if conteudo.count_chars(alfabeto::vale_procurar) > 0 { alfabeto::procurar(&conteudo.text()) } else { Vec::new() })
    }

    /// (aba, versão do texto): a chave das contagens guardadas.
    fn chave(&self) -> (u64, u64) {
        (self.abas[self.ativa].id, self.conteudo().version())
    }

    /// Todo texto novo começa na versão 0: a contagem guardada pode ser da aba que estava no lugar.
    fn esquecer_contagens(&self) {
        self.estatisticas.take();
        self.ocultos.take();
        self.erro_json.take();
        self.suspeitas.take();
        self.contagem_selecao.take();
    }

    /// As palavras suspeitas sem repetir, na ordem do texto.
    fn palavras_suspeitas(lista: &[alfabeto::Suspeita]) -> Vec<String> {
        let mut palavras: Vec<String> = Vec::new();
        for s in lista {
            if !palavras.contains(&s.palavra) {
                palavras.push(s.palavra.clone());
            }
        }
        palavras
    }

    /// O hexadecimal, se é o da aba ativa.
    fn hex_ativo(&self) -> Option<&Content> {
        self.hex.as_ref().filter(|(id, _)| *id == self.abas[self.ativa].id).map(|(_, h)| h)
    }

    fn conteudo(&self) -> &Content {
        self.abas[self.ativa].conteudo.as_ref().expect("a aba ativa está carregada")
    }

    fn nova_aba(&mut self, caminho: Option<PathBuf>) {
        self.abas.push(Aba::nova(self.proximo_id, caminho));
        self.proximo_id += 1;
        self.ativar(self.abas.len() - 1);
    }

    fn fechar_aba(&mut self, id: u64) {
        let Some(i) = self.abas.iter().position(|a| a.id == id) else { return };
        let _ = std::fs::remove_file(arquivo::recuperacao(id));
        if let Some(p) = self.abas.remove(i).caminho {
            self.fechadas.push(p);
        }
        if self.abas.is_empty() {
            self.abas.push(Aba::nova(self.proximo_id, None));
            self.proximo_id += 1;
        }
        let ativa = if i < self.ativa || self.ativa >= self.abas.len() { self.ativa.saturating_sub(1) } else { self.ativa };
        self.ativar(ativa);
        self.guardar_sessao();
    }

    /// Copia o que não foi salvo para a recuperação e grava a lista de abas.
    fn guardar_sessao(&mut self) {
        for aba in &mut self.abas {
            let Some(c) = &aba.conteudo else { continue };
            let copia = arquivo::recuperacao(aba.id);
            if aba.salvo != Some(c.version()) {
                if aba.copiado != c.version() || !copia.exists() {
                    let _ = std::fs::create_dir_all(copia.parent().expect("tem pasta"));
                    match arquivo::gravar(&copia, c.text().as_bytes()) {
                        Ok(_) => aba.copiado = c.version(),
                        Err(e) => self.aviso = Some(format!("Não guardou a cópia de recuperação: {e}")),
                    }
                }
            } else {
                let _ = std::fs::remove_file(copia);
            }
        }
        self.guardar_postits();
        let lista: Vec<AbaSalva> = self.abas.iter().map(|a| AbaSalva { id: a.id, caminho: a.caminho.clone(), markdown: a.markdown, json: a.json, cod: a.conteudo.as_ref().map_or(a.cod_salva, |_| Some(a.cod)), quebra: a.converter.then_some(a.quebra) }).collect();
        if let Err(e) = arquivo::gravar_sessao(self.ativa, &lista) {
            self.aviso = Some(format!("Não guardou a sessão: {e}"));
        }
    }

    /// Grava o texto dos post-its que mudaram e a lista (cor, aberto).
    fn guardar_postits(&mut self) {
        for p in &mut self.postits {
            if p.gravado != p.conteudo.version() {
                let caminho = arquivo::texto_postit(p.id);
                let _ = std::fs::create_dir_all(caminho.parent().expect("tem pasta"));
                match arquivo::gravar(&caminho, p.conteudo.text().as_bytes()) {
                    Ok(_) => p.gravado = p.conteudo.version(),
                    Err(e) => self.aviso = Some(format!("Não guardou o post-it: {e}")),
                }
            }
        }
        let lista: Vec<PostItSalvo> = self.postits.iter().map(|p| PostItSalvo { id: p.id, cor: p.cor, aberto: p.aberto, fixo: p.fixo, posicao: p.posicao, excluido: p.excluido }).collect();
        if let Err(e) = arquivo::gravar_postits(&lista) {
            self.aviso = Some(format!("Não guardou os post-its: {e}"));
        }
    }

    fn abrir_postit(&mut self, i: usize) -> Task<Msg> {
        let p = &mut self.postits[i];
        p.aberto = true;
        p.confirmar = false;
        // Fechar pelo sistema (Alt+F4) também passa pela pergunta.
        let s = Settings { title: "Post-it".into(), size: Size::new(280.0, 280.0), min_size: Some(Size::new(180.0, 140.0)), decorations: false, transparent: true, close_on_request: false, app_id: Some("feathernotes".into()), position: p.posicao, skip_taskbar: true, ..Default::default() };
        let fixo = p.fixo.then(|| Task::window_of(WindowId(p.id), WindowCmd::Level(WindowLevel::AlwaysOnBottom)));
        Task::batch([Task::open_window(WindowId(p.id), s)].into_iter().chain(fixo).chain(recortar(WindowId(p.id))))
    }

    /// A janela fecha: o post-it vazio some de vez; `excluir` manda para a lixeira da lista; o resto
    /// fica guardado na lista.
    fn postit_fechou(&mut self, id: u64, excluir: bool) {
        let Some(i) = self.postits.iter().position(|p| p.id == id) else { return };
        if self.postits[i].conteudo.text().trim().is_empty() {
            self.apagar_postit(i);
        } else {
            self.postits[i].aberto = false;
            self.postits[i].excluido = excluir;
        }
        self.guardar_postits();
    }

    /// Um post-it novo, aberto, com `texto` (vazio, ou o selecionado na aba).
    fn novo_postit(&mut self, texto: &str) -> Task<Msg> {
        self.menu = false;
        let id = self.postits.iter().map(|p| p.id + 1).max().unwrap_or(1);
        // A cor seguinte à do último: post-its novos não ficam todos iguais.
        let cor = self.postits.last().map_or(0, |p| (p.cor + 1) % CORES_POSTIT.len());
        self.postits.push(PostIt { id, conteudo: Content::with_text(texto), cor, aberto: true, fixo: false, posicao: None, excluido: false, confirmar: false, gravado: 0 });
        let t = self.abrir_postit(self.postits.len() - 1);
        // Com texto, ele já vai para o disco (a versão 0 conta como gravada).
        if !texto.is_empty() {
            self.postits.last_mut().expect("acabou de entrar").gravado = u64::MAX;
        }
        self.guardar_postits();
        t
    }

    fn apagar_postit(&mut self, i: usize) {
        let p = self.postits.remove(i);
        let _ = std::fs::remove_file(arquivo::texto_postit(p.id));
    }

    /// A lista de post-its (e a lixeira), no lugar do painel de propriedades.
    fn lista_postits(&self, c: Cores) -> Element<'_, Msg> {
        let linha = || container(Space::new(Length::FILL, 1.0)).style(caixa(c.borda, Border::default()));
        fn cartao<'a>(c: Cores, filhos: Vec<Element<'a, Msg>>) -> Container<'a, Msg> {
            container(column(filhos)).width(Length::FILL).style(caixa(c.papel, Border::rounded(10.0).color(c.borda, 1.0)))
        }
        let bolinha = |cor: usize| container(Space::new(12.0, 12.0)).style(caixa(Color::hex(CORES_POSTIT[cor].1).expect("cor"), Border::rounded(6.0)));
        let resumo = PostIt::resumo;
        let mut vivos: Vec<Element<'_, Msg>> = Vec::new();
        for p in self.postits.iter().filter(|p| !p.excluido) {
            if !vivos.is_empty() {
                vivos.push(linha().into());
            }
            let estado = if p.aberto { "Aberto" } else { "Fechado" };
            let corpo = row![bolinha(p.cor), column![text(resumo(p)).size(13).color(c.texto), text(estado).size(11).color(c.mudo)].spacing(2), horizontal_space()].spacing(10).align(Align::Center).width(Length::FILL);
            vivos.push(button(corpo).on_press(Msg::AbrirPostIt(p.id)).width(Length::FILL).padding([9u16, 14]).style(plano(c, false)).into());
        }
        let mut lixo: Vec<Element<'_, Msg>> = Vec::new();
        for p in self.postits.iter().filter(|p| p.excluido) {
            if !lixo.is_empty() {
                lixo.push(linha().into());
            }
            let acao = |rotulo, m, vermelho| button(text(rotulo).size(12).color(if vermelho { Color::rgb8(0xc0, 0x1c, 0x28) } else { c.texto })).on_press(m).padding([4u16, 8]).style(plano(c, false));
            lixo.push(
                row![bolinha(p.cor), text(resumo(p)).size(13).color(c.mudo).width(Length::FILL), acao("Restaurar", Msg::RestaurarPostIt(p.id), false), acao("Apagar", Msg::ApagarPostIt(p.id), true)]
                    .spacing(6)
                    .align(Align::Center)
                    .padding([6u16, 10])
                    .into(),
            );
        }
        let fechados = self.postits.iter().any(|p| !p.aberto && !p.excluido);
        let topo = row![text("Post-its").size(14).font(Font::SEMIBOLD).color(c.texto), horizontal_space()]
            .push_maybe(fechados.then(|| pilula(c, "Abrir todos", false, Msg::MostrarPostIts)))
            .push(pilula(c, "Novo", false, Msg::NovoPostIt))
            .spacing(4)
            .align(Align::Center);
        let mut painel = column![topo].spacing(14).padding(16.0).width(Length::FILL);
        painel = if vivos.is_empty() { painel.push(text("Nenhum post-it ainda. Crie um com Shift+Ctrl+N.").size(13).color(c.mudo)) } else { painel.push(cartao(c, vivos)) };
        if !lixo.is_empty() {
            painel = painel.push(text("Lixeira").size(14).font(Font::SEMIBOLD).color(c.texto)).push(cartao(c, lixo));
        }
        row![container(Space::new(1.0, Length::FILL)).style(caixa(c.borda, Border::default())), container(scrollable(painel)).width(320.0).height(Length::FILL).style(caixa(c.rodape, Border::default()))].into()
    }

    fn postit<'a>(&'a self, p: &'a PostIt) -> Element<'a, Msg> {
        let (fundo, barra) = CORES_POSTIT[p.cor];
        let (fundo, barra, tinta) = (Color::hex(fundo).expect("cor"), Color::hex(barra).expect("cor"), Color::hex(TINTA_POSTIT).expect("cor"));
        let proxima = Color::hex(CORES_POSTIT[(p.cor + 1) % CORES_POSTIT.len()].0).expect("cor");
        let id = p.id;
        let sobre = move |_: &Theme, s: Status| Style { background: matches!(s, Status::Hovered | Status::Pressed).then(|| tinta.alpha(0.1).into()), border: Border::rounded(6.0), ..Default::default() };
        let botao = |icone, m| button(container(traco(icone, 14.0, tinta)).center()).on_press(m).width(28.0).height(26.0).padding(0.0).style(sobre);
        let cor = tooltip(button(container(container(Space::new(14.0, 14.0)).style(caixa(proxima, Border::rounded(7.0).color(tinta.alpha(0.35), 1.0)))).center()).on_press(Msg::PostItCor(id)).width(28.0).height(26.0).padding(0.0).style(sobre), "Trocar a cor", TooltipPosition::Bottom);
        let abrir_notas = button(container(pena(15.0)).center()).on_press(Msg::MostrarPrincipal).width(28.0).height(26.0).padding(0.0).style(sobre);
        let topo = row![
            tooltip(abrir_notas, "Abrir o FeatherNotes", TooltipPosition::Bottom),
            tooltip(botao(ICONE_MAIS, Msg::NovoPostIt), "Novo post-it", TooltipPosition::Bottom),
            cor,
            mouse_area(Space::new(Length::FILL, 26.0)).on_press(Msg::PostItArrastar(id)),
        ]
        // O Wayland não deixa o app pôr a janela no fundo: o alfinete não faria nada.
        .push_maybe((!wayland()).then(|| {
            tooltip(
                button(container(traco(ICONE_ALFINETE, 14.0, if p.fixo { tinta } else { tinta.alpha(0.45) })).center()).on_press(Msg::PostItFixar(id)).width(28.0).height(26.0).padding(0.0).style(move |t, s| {
                    let mut st = sobre(t, s);
                    if p.fixo {
                        st.background = Some(tinta.alpha(0.14).into());
                    }
                    st
                }),
                if p.fixo { "Soltar do fundo da tela" } else { "Prender no fundo da tela" },
                TooltipPosition::Bottom,
            )
        }))
        .push(tooltip(botao(ICONE_X, Msg::PostItFechar(id)), "Fechar", TooltipPosition::Bottom))
        .spacing(2)
        .align(Align::Center)
        .padding([3u16, 4]);
        let editor = text_editor(&p.conteudo)
            .size(15.0)
            .font(Font::DEFAULT)
            .wrap(true)
            .markdown(true)
            // Post-it é curto: procura a cada quadro, sem guardar.
            .warnings(avisos(if p.conteudo.count_chars(alfabeto::vale_procurar) > 0 { alfabeto::procurar(&p.conteudo.text()) } else { Vec::new() }))
            .on_link(Msg::AbrirLink)
            .padding(Padding { top: 6.0, right: 14.0, bottom: 10.0, left: 14.0 })
            .on_change(Msg::PostItMudou)
            .autofocus(1)
            .style(move |_, _| Style::default().background(Color::TRANSPARENT).text_color(tinta));
        let corpo = column![container(topo).width(Length::FILL).style(caixa(barra, Border::default())), editor];
        let alca = |d: ResizeDirection| mouse_area(Space::new(14.0, 14.0)).on_press(Msg::PostItPuxar(id, d)).cursor_icon(CursorIcon::SeResize);
        let canto = container(alca(ResizeDirection::SouthEast)).width(Length::FILL).height(Length::FILL).align_x(Align::End).align_y(Align::End);
        let mut camadas = stack![corpo, canto];
        if p.confirmar {
            let resposta = |rotulo, r: Option<bool>, cor: Color, fundo: Option<Color>| {
                button(text(rotulo).size(12).color(cor)).on_press(Msg::PostItResposta(id, r)).padding([5u16, 10]).style(move |t, s| {
                    let mut st = sobre(t, s);
                    st.background = st.background.or(fundo.map(Into::into));
                    st
                })
            };
            let cartao = container(
                column![
                    text("Fechar este post-it?").size(13).font(Font::SEMIBOLD).color(tinta),
                    text("Fechar guarda na lista de post-its; excluir manda para a lixeira dela.").size(12).color(tinta.alpha(0.7)),
                    row![resposta("Excluir", Some(true), Color::rgb8(0xc0, 0x1c, 0x28), None), horizontal_space(), resposta("Cancelar", None, tinta, None), resposta("Fechar", Some(false), Color::WHITE, Some(tinta))].spacing(4).align(Align::Center),
                ]
                .spacing(8),
            )
            .padding(12.0)
            .width(Length::FILL)
            .style(move |_| Style::default().background(fundo).border(Border::rounded(8.0).color(tinta.alpha(0.25), 1.0)).shadow(Shadow { color: Color::BLACK.alpha(0.18), offset: Point::new(0.0, 4.0), blur: 14.0 }));
            let veu = container(Space::new(Length::FILL, Length::FILL)).style(caixa(tinta.alpha(0.12), Border::rounded(RAIO_JANELA)));
            camadas = camadas.push(stack![mouse_area(veu).on_press(Msg::PostItResposta(id, None)), container(cartao).width(Length::FILL).height(Length::FILL).padding(12.0).center()]);
        }
        container(camadas).width(Length::FILL).height(Length::FILL).clip(true).style(move |_| Style::default().background(fundo).border(Border::rounded(RAIO_JANELA).color(tinta.alpha(0.15), 1.0)).text_color(tinta)).into()
    }

    /// Depois de uma edição: a cópia de recuperação sai em 2 s (uma só para várias teclas).
    fn mudou(&mut self) -> Task<Msg> {
        self.aviso = None;
        self.agendar_copia()
    }

    /// A cópia em 2 s sem apagar o recado do rodapé (mexer num post-it não esconde o "Não salvou…").
    fn agendar_copia(&mut self) -> Task<Msg> {
        if self.copia_agendada {
            return Task::none();
        }
        self.copia_agendada = true;
        Task::perform(espera(Duration::from_secs(2)), |_| Msg::Copiar)
    }

    fn salvar(&mut self, id: u64, caminho: PathBuf) -> bool {
        let Some(aba) = self.abas.iter_mut().find(|a| a.id == id) else { return false };
        let Some(c) = &aba.conteudo else { return false };
        let mut texto = c.text();
        if aba.converter {
            texto = texto.replace("\r\n", "\n").replace('\r', "\n");
            if aba.quebra != Quebra::Lf {
                texto = texto.replace('\n', aba.quebra.str());
            }
        }
        // Outro programa mudou o arquivo: a primeira tentativa avisa, a segunda grava por cima.
        if aba.caminho.as_ref() == Some(&caminho) {
            let agora = modificado_em(&caminho);
            if agora.is_some() && aba.modificado.is_some() && agora != aba.modificado {
                (aba.modificado, aba.mudou_fora) = (agora, true);
                self.aviso = Some("O arquivo mudou no disco depois que abriu. Salve de novo para gravar por cima, ou recarregue.".into());
                return false;
            }
        }
        // Nada some em silêncio: caractere que não cabe na codificação impede salvar.
        let bytes = match aba.cod.gravar(&texto) {
            Ok(b) => b,
            Err(faltam) => {
                let lista: String = faltam.iter().take(8).collect::<Vec<_>>().iter().map(|c| format!("“{c}” ")).collect();
                self.aviso = Some(format!("Não salvou: {} caractere(s) não cabem em {} ({lista}). Escolha UTF-8 nas propriedades.", faltam.len(), aba.cod.nome()));
                return false;
            }
        };
        match arquivo::gravar(&caminho, &bytes) {
            Ok(()) => {
                aba.salvo = Some(c.version());
                (aba.modificado, aba.mudou_fora, aba.tamanho) = (modificado_em(&caminho), false, bytes.len() as u64);
                if aba.caminho.as_ref() != Some(&caminho) {
                    aba.markdown = eh_markdown(&caminho);
                    aba.json = eh_json(&caminho);
                }
                aba.caminho = Some(caminho);
                self.aviso = Some("Salvo".into());
                self.guardar_sessao();
                true
            }
            Err(e) => {
                self.aviso = Some(format!("Não salvou: {e}"));
                false
            }
        }
    }

    /// Salva a aba; sem arquivo ainda, pergunta onde. `fechar` fecha a aba depois.
    fn salvar_aba(&mut self, id: u64, como: bool, fechar: bool) -> Task<Msg> {
        let Some(aba) = self.abas.iter().find(|a| a.id == id) else { return Task::none() };
        match aba.caminho.clone() {
            Some(p) if !como => {
                if self.salvar(id, p) && fechar {
                    self.fechar_aba(id);
                }
                Task::none()
            }
            atual => {
                let nome = aba.nome();
                let pasta = atual.as_ref().and_then(|p| p.parent()).map(|p| p.to_path_buf()).or_else(dirs::document_dir);
                Task::perform(
                    async move {
                        // O formato do nome atual vem primeiro: é o filtro que o diálogo seleciona.
                        let ext = std::path::Path::new(&nome).extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
                        let (mesmo, outros): (Vec<_>, Vec<_>) = FORMATOS.iter().partition(|(_, e)| e.contains(&ext.as_str()));
                        let mut d = rfd::AsyncFileDialog::new().set_file_name(nome);
                        for (rotulo, exts) in mesmo.into_iter().chain(outros) {
                            d = d.add_filter(rotulo, exts);
                        }
                        d = d.add_filter("Todos os arquivos", &["*"]);
                        if let Some(p) = pasta {
                            d = d.set_directory(p);
                        }
                        d.save_file().await.map(|f| f.path().to_path_buf())
                    },
                    move |p| Msg::SalvarEm(id, p, fechar),
                )
            }
        }
    }

    /// Lê de novo os bytes do arquivo com outra codificação (`None` = detectar).
    fn reabrir(&mut self, cod: Option<Cod>) {
        let aba = &mut self.abas[self.ativa];
        let Some(p) = aba.caminho.clone() else {
            self.aviso = Some("Ainda não salvo: não há bytes para reabrir. Use “Converter para”.".into());
            return;
        };
        if aba.alterada() {
            self.aviso = Some("Salve ou descarte as alterações antes de reabrir com outra codificação".into());
            return;
        }
        match ler_arquivo(&p) {
            Ok(bytes) => {
                let cod = cod.unwrap_or_else(|| codificacao::detectar(&bytes));
                let (texto, ruim) = cod.ler(&bytes);
                aba.cod = cod;
                aba.quebra = Quebra::de(&texto);
                aba.acentos_quebrados = codificacao::consertar_acentos(&texto).is_some();
                aba.conteudo = Some(Content::with_text(&texto));
                aba.salvo = Some(0);
                aba.converter = false;
                (aba.modificado, aba.mudou_fora, aba.tamanho) = (modificado_em(&p), false, bytes.len() as u64);
                self.esquecer_contagens();
                self.aviso = ruim.then(|| format!("Alguns bytes não fazem sentido em {}: viraram �", cod.nome()));
            }
            Err(e) => self.aviso = Some(format!("Não abriu: {e}")),
        }
    }

    /// O arquivo da aba ativa mudou no disco (log que cresce, config que outro programa reescreveu)?
    /// Sem alterações aqui, recarrega no mesmo lugar; com elas, só marca para o rodapé avisar.
    fn conferir_disco(&mut self) {
        let aba = &mut self.abas[self.ativa];
        let (Some(p), Some(c)) = (aba.caminho.clone(), &aba.conteudo) else { return };
        let agora = modificado_em(&p);
        // Sumiu (pendrive fora, apagado) ou não mudou: nada a fazer.
        if agora.is_none() || agora == aba.modificado || aba.mudou_fora {
            return;
        }
        if aba.alterada() {
            aba.mudou_fora = true;
            return;
        }
        // Log crescendo: lê só o pedaço novo e põe no fim, sem perguntar e sem reler o arquivo todo.
        let (linha, coluna) = c.cursor();
        let no_fim = linha == c.line_count();
        c.set_cursor(usize::MAX, usize::MAX);
        // Antes do primeiro quadro o editor não existe e o cursor não anda: relê.
        let montado = c.cursor() != (1, 1);
        let cauda = cauda(c);
        if let Some((novo, falta_quebra)) = montado.then(|| acrescimo(&p, aba.tamanho, aba.cod, &cauda)).flatten() {
            // Pedaço e fim só com letras comuns: a lista de palavras suspeitas segue a mesma, sem varrer o texto todo.
            let comum = |t: &str| !t.chars().any(alfabeto::vale_procurar);
            let chave = (aba.id, c.version());
            let suspeitas = self.suspeitas.take().filter(|(k, _)| *k == chave && comum(&novo) && comum(&cauda));
            let texto = novo.replace("\r\n", "\n");
            if falta_quebra {
                c.insert(&format!("\n{}", texto.strip_suffix('\n').unwrap_or(&texto)));
            } else {
                c.insert(&texto);
            }
            if no_fim {
                c.set_cursor(usize::MAX, usize::MAX);
            } else {
                c.set_cursor(linha, coluna);
            }
            aba.salvo = Some(c.version());
            aba.tamanho += novo.len() as u64;
            aba.modificado = agora;
            let chave = (aba.id, c.version());
            self.esquecer_contagens();
            self.suspeitas.replace(suspeitas.map(|(_, v)| (chave, v)));
            return;
        }
        // Se não der para reler, o texto fica e o cursor também.
        c.set_cursor(linha, coluna);
        let cod = aba.cod;
        self.reabrir(Some(cod));
        // Não releu (cresceu demais, sem permissão): o aviso de erro fica e o rodapé oferece recarregar.
        let aba = &mut self.abas[self.ativa];
        if aba.modificado != agora {
            aba.mudou_fora = true;
            return;
        }
        self.conteudo().go_to_line(linha);
        self.aviso = Some("Recarregado: o arquivo mudou no disco".into());
    }

    /// Na décima abertura, uma vez só, o app pergunta como está sendo usar.
    fn contar_abertura(&mut self) {
        let mut perguntar = false;
        self.mudar_prefs(|p| perguntar = opiniao::ao_abrir(&mut p.aberturas));
        if perguntar {
            self.opiniao = Some(Default::default());
        }
    }

    fn mudar_prefs(&mut self, f: impl FnOnce(&mut Preferencias)) {
        f(&mut self.prefs);
        arquivo::gravar_preferencias(&self.prefs);
    }
}

/// Uma contagem guardada com a chave (aba, versão do texto).
type Lembrado<T, K = (u64, u64)> = std::cell::RefCell<Option<(K, T)>>;

/// O valor guardado para a `chave` (aba, versão); calcula de novo só quando o texto muda.
fn lembrar<T: Clone, K: PartialEq>(cache: &Lembrado<T, K>, chave: K, calcular: impl FnOnce() -> T) -> T {
    let mut cache = cache.borrow_mut();
    match &*cache {
        Some((k, v)) if *k == chave => v.clone(),
        _ => {
            let v = calcular();
            *cache = Some((chave, v.clone()));
            v
        }
    }
}

/// Abre um link (http, mailto) ou uma pasta com o programa padrão do sistema.
#[cfg(not(windows))]
fn abrir_no_sistema(alvo: impl AsRef<std::ffi::OsStr>) -> std::io::Result<()> {
    let programa = if cfg!(target_os = "macos") { "open" } else { "xdg-open" };
    std::process::Command::new(programa).arg(alvo).spawn().map(drop)
}

/// Pela API do Windows, que recebe o endereço inteiro e diz se falhou; o `explorer` tem sintaxe própria (vírgulas, `/opção`) e não avisa.
#[cfg(windows)]
fn abrir_no_sistema(alvo: impl AsRef<std::ffi::OsStr>) -> std::io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL};
    let alvo: Vec<u16> = alvo.as_ref().encode_wide().chain([0]).collect();
    // SAFETY: texto terminado em zero; os outros ponteiros podem ser nulos. O winit já iniciou o COM nesta thread.
    let r = unsafe { ShellExecuteW(std::ptr::null_mut(), std::ptr::null(), alvo.as_ptr(), std::ptr::null(), std::ptr::null(), SW_SHOWNORMAL) };
    // Até 32 é erro (documentação do ShellExecuteW).
    if r as isize > 32 { Ok(()) } else { Err(std::io::Error::last_os_error()) }
}

/// Acima disto o arquivo não abre: o texto ocupa várias vezes o tamanho na memória, e um log de
/// alguns GB derrubaria o app (com os post-its e o que não foi copiado para a recuperação).
const MAIOR_ARQUIVO: u64 = 512 << 20;

/// Os bytes do arquivo; erro `FileTooLarge` acima de `MAIOR_ARQUIVO`.
/// [palavras, caracteres sem espaço, caracteres sem as quebras de linha], numa passada só
/// (eram três: num log de 50 MB, 130 ms viraram 55).
fn contar(t: &str) -> [usize; 3] {
    let (mut palavras, mut sem_espaco, mut todos, mut dentro) = (0, 0, 0, false);
    for c in t.chars() {
        let espaco = c.is_whitespace();
        palavras += usize::from(!espaco && !dentro);
        sem_espaco += usize::from(!espaco);
        todos += usize::from(c != '\n' && c != '\r');
        dentro = !espaco;
    }
    [palavras, sem_espaco, todos]
}

fn ler_arquivo(p: &std::path::Path) -> std::io::Result<Vec<u8>> {
    let tamanho = std::fs::metadata(p)?.len();
    if tamanho > MAIOR_ARQUIVO {
        return Err(std::io::Error::new(std::io::ErrorKind::FileTooLarge, format!("tem {} MB, e o limite é {} MB", tamanho >> 20, MAIOR_ARQUIVO >> 20)));
    }
    std::fs::read(p)
}

/// A data de modificação do arquivo; `None` se não existe ou não deu para ler.
fn modificado_em(p: &std::path::Path) -> Option<std::time::SystemTime> {
    std::fs::metadata(p).and_then(|m| m.modified()).ok()
}

/// Letra de palavra: o que não pode estar colado num achado de "palavra inteira".
fn letra_de_palavra(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// A próxima ocorrência de `termo` em `linha` a partir do byte `desde` que é palavra inteira
/// (sem letra, número ou _ colado dos lados). Devolve (início, fim) em bytes.
fn achar_palavra(linha: &str, termo: &str, desde: usize, maiusculas: bool) -> Option<(usize, usize)> {
    let igual = |a: char, b: char| if maiusculas { a == b } else { a == b || a.to_lowercase().eq(b.to_lowercase()) };
    let n = termo.chars().count();
    if n == 0 {
        return None;
    }
    linha.char_indices().filter(|&(i, _)| i >= desde).find_map(|(i, _)| {
        let mut resto = linha[i..].char_indices();
        let casa = termo.chars().all(|t| resto.next().is_some_and(|(_, x)| igual(x, t)));
        if !casa {
            return None;
        }
        let fim = resto.next().map_or(linha.len(), |(k, _)| i + k);
        let antes = linha[..i].chars().next_back().is_some_and(letra_de_palavra);
        let depois = linha[fim..].chars().next().is_some_and(letra_de_palavra);
        (!antes && !depois).then_some((i, fim))
    })
}

/// A linha com cada palavra inteira `termo` trocada por `novo`, e quantas trocou.
fn trocar_palavras(linha: &str, termo: &str, novo: &str, maiusculas: bool) -> (String, usize) {
    let (mut saida, mut desde, mut n) = (String::new(), 0, 0);
    while let Some((a, z)) = achar_palavra(linha, termo, desde, maiusculas) {
        saida.push_str(&linha[desde..a]);
        saida.push_str(novo);
        desde = z;
        n += 1;
    }
    saida.push_str(&linha[desde..]);
    (saida, n)
}

/// A seleção é uma ocorrência de `termo` como palavra inteira (o "Substituir" troca ela).
fn selecao_eh_palavra(c: &Content, termo: &str, maiusculas: bool) -> bool {
    let Some(sel) = c.selection() else { return false };
    let (linha, cursor) = c.cursor();
    let Some(texto) = c.line(linha) else { return false };
    let n = sel.chars().count();
    // O cursor fica no fim da seleção que o "Próximo" fez e no começo da que o "Anterior" fez; a coluna conta letras, a partir de 1.
    [(cursor - 1).checked_sub(n), Some(cursor - 1)].into_iter().flatten().any(|ini| {
        let byte = texto.char_indices().nth(ini).map_or(texto.len(), |(b, _)| b);
        achar_palavra(&texto, termo, byte, maiusculas).is_some_and(|(a, z)| a == byte && texto[a..z] == sel)
    })
}

/// Seleciona a próxima palavra inteira `termo` depois do cursor, ou a `anterior` (dá a volta no texto).
fn achar_palavra_inteira(c: &Content, termo: &str, maiusculas: bool, anterior: bool) -> bool {
    let mut primeira = None;
    while if anterior { c.find_previous(termo, maiusculas) } else { c.find_next(termo, maiusculas) } {
        if selecao_eh_palavra(c, termo, maiusculas) {
            return true;
        }
        // Deu a volta no texto sem achar nenhuma inteira.
        let aqui = c.cursor();
        match primeira {
            None => primeira = Some(aqui),
            Some(p) if p == aqui => return false,
            _ => {}
        }
    }
    false
}

/// O fim do texto na tela: a última linha com algo escrito e as vazias depois dela.
fn cauda(c: &Content) -> String {
    let mut vazias = String::new();
    for l in (1..=c.line_count()).rev() {
        match c.line(l) {
            Some(t) if !t.is_empty() => return t + &vazias,
            _ => vazias.push('\n'),
        }
    }
    vazias
}

/// O texto que entrou no fim do arquivo desde `lido` bytes, se ele só cresceu (log), e se falta a
/// quebra antes dele: o editor guarda "a\n" como uma linha só, com a quebra escondida nela. `None` se
/// encolheu, foi reescrito (o fim antigo não bate com a `cauda` da aba) ou não é UTF-8:
/// aí relê tudo. Uma letra cortada no meio pelo outro programa fica para a próxima vez.
fn acrescimo(p: &std::path::Path, lido: u64, cod: Cod, cauda: &str) -> Option<(String, bool)> {
    use std::io::{Read, Seek, SeekFrom};
    if !matches!(cod, Cod::Utf8 | Cod::Utf8Bom) || lido == 0 || cauda.trim_matches('\n').is_empty() {
        return None;
    }
    let total = tamanho_em(p);
    if total <= lido || total - lido > MAIOR_ARQUIVO {
        return None;
    }
    // Espaço para cada quebra ser "\r\n" e mais uma no fim.
    let k = (cauda.len() as u64 + cauda.matches('\n').count() as u64 + 2).min(lido);
    let mut f = std::fs::File::open(p).ok()?;
    f.seek(SeekFrom::Start(lido - k)).ok()?;
    let mut bytes = Vec::new();
    f.take(total - lido + k).read_to_end(&mut bytes).ok()?;
    let (antigo, novo) = bytes.split_at(k as usize);
    // O corte pode cair no meio de uma letra: só o fim importa.
    let crlf = antigo.ends_with(b"\r\n");
    let antigo = String::from_utf8_lossy(antigo).replace("\r\n", "\n");
    let sem_quebra = antigo.strip_suffix('\n').is_some_and(|a| a.ends_with(cauda));
    if !sem_quebra && !antigo.ends_with(cauda) {
        return None;
    }
    let novo = match std::str::from_utf8(novo) {
        Ok(t) => t,
        Err(e) if e.error_len().is_none() => std::str::from_utf8(&novo[..e.valid_up_to()]).ok()?,
        Err(_) => return None,
    };
    // Relê a linha ainda pela metade (a quebra escondida iria parar depois dela) e a quebra diferente
    // da última (o editor repete a dela): o texto da aba tem de ficar igual ao do disco.
    let mesma_quebra = novo.matches("\r\n").count() == if crlf { novo.matches('\n').count() } else { 0 };
    (mesma_quebra && (!sem_quebra || novo.ends_with('\n'))).then(|| (novo.to_owned(), sem_quebra))
}

fn tamanho_em(p: &std::path::Path) -> u64 {
    std::fs::metadata(p).map_or(0, |m| m.len())
}

/// Sessão Wayland no Linux (o winit escolhe o Wayland quando ele existe).
fn wayland() -> bool {
    cfg!(target_os = "linux") && std::env::var_os("WAYLAND_DISPLAY").is_some()
}

fn eh_markdown(p: &std::path::Path) -> bool {
    p.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("md") || e.eq_ignore_ascii_case("markdown"))
}

fn eh_json(p: &std::path::Path) -> bool {
    p.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("json"))
}

fn escuro(t: Tema) -> bool {
    match t {
        Tema::Claro => false,
        Tema::Escuro => true,
        Tema::Automatico => arquivo::sistema_escuro(),
    }
}

/// Um futuro que termina depois de `d`, sem prender uma thread do pool dormindo.
fn espera(d: Duration) -> impl std::future::Future<Output = ()> + Send {
    let (pronto, sinal) = futures::channel::oneshot::channel();
    std::thread::spawn(move || {
        std::thread::sleep(d);
        let _ = pronto.send(());
    });
    async move {
        let _ = sinal.await;
    }
}

/// Um tique a cada `d`, de uma thread que dorme; para sozinha quando o app solta o fluxo.
fn tique(d: Duration) -> impl futures::Stream<Item = ()> + Send {
    let (mut envia, recebe) = futures::channel::mpsc::channel(1);
    std::thread::spawn(move || loop {
        if envia.is_closed() {
            return;
        }
        let _ = envia.try_send(());
        std::thread::sleep(d);
    });
    recebe
}

// ---------- Cores e ícones ----------

#[derive(Clone, Copy)]
struct Cores {
    barra: Color,
    papel: Color,
    rodape: Color,
    borda: Color,
    texto: Color,
    mudo: Color,
    numeros: Color,
    sobre: Color,
    acento: Color,
}

impl Notas {
    fn cores(&self) -> Cores {
        let h = |s: &str| Color::hex(s).expect("cor válida");
        if self.escuro {
            Cores { barra: h("#202329").alpha(0.96), papel: h("#17191d"), rodape: h("#1c1e23"), borda: h("#2d3139"), texto: h("#e6e8eb"), mudo: h("#a3a9b0"), numeros: h("#5c626b"), sobre: Color::WHITE.alpha(0.08), acento: h("#5b9cf0") }
        } else {
            Cores { barra: h("#e8ecf3").alpha(0.96), papel: h("#ffffff"), rodape: h("#f6f7f9"), borda: h("#dfe3ea"), texto: h("#1f2328"), mudo: h("#4a4f55"), numeros: h("#a0a5ab"), sobre: Color::BLACK.alpha(0.06), acento: h(COR_APP) }
        }
    }
}

const ICONE_MENU: &str = r#"<path d="M4 6h16M4 12h16M4 18h16"/>"#;
const ICONE_MAIS: &str = r#"<path d="M12 5v14M5 12h14"/>"#;
const ICONE_X: &str = r#"<path d="M18 6L6 18M6 6l12 12"/>"#;
const ICONE_MINIMIZAR: &str = r#"<path d="M5 12h14"/>"#;
const ICONE_MAXIMIZAR: &str = r#"<rect x="5" y="5" width="14" height="14" rx="1"/>"#;
const ICONE_MENOS_ZOOM: &str = r#"<circle cx="11" cy="11" r="7"/><path d="M21 21l-4.3-4.3M8 11h6"/>"#;
const ICONE_MAIS_ZOOM: &str = r#"<circle cx="11" cy="11" r="7"/><path d="M21 21l-4.3-4.3M8 11h6M11 8v6"/>"#;
const ICONE_INFO: &str = r#"<circle cx="12" cy="12" r="9"/><path d="M12 16v-5M12 8h.01"/>"#;
const ICONE_SETA: &str = r#"<path d="M6 9l6 6 6-6"/>"#;
const ICONE_ACIMA: &str = r#"<path d="M6 15l6-6 6 6"/>"#;
const ICONE_LINK: &str = r#"<path d="M10 13a5 5 0 0 0 7.5.5l3-3a5 5 0 0 0-7-7l-1.7 1.7"/><path d="M14 11a5 5 0 0 0-7.5-.5l-3 3a5 5 0 0 0 7 7l1.7-1.7"/>"#;
const ICONE_TABELA: &str = r#"<rect x="4" y="5" width="16" height="14" rx="2"/><path d="M4 10h16M4 14.5h16M10 5v14"/>"#;
const ICONE_TAREFA: &str = r#"<rect x="4" y="4" width="16" height="16" rx="4"/><path d="M8.5 12.5l2.5 2.5 4.5-5"/>"#;
const ICONE_CERTO: &str = r#"<path d="M5 12.5l4.5 4.5L19 7.5" stroke-width="3"/>"#;
const ICONE_ALFINETE: &str = r#"<path d="M9 4h6l-1 6 3 3v2H7v-2l3-3z"/><path d="M12 15v5"/>"#;
const ICONE_PASTA: &str = r#"<path d="M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z"/>"#;

thread_local! {
    // Cada SVG é analisado uma vez; o mesmo `Svg` também reaproveita o cache de rasterização.
    static SVGS: std::cell::RefCell<std::collections::HashMap<&'static str, Svg>> = Default::default();
}

fn svg_cache(chave: &'static str, fonte: impl FnOnce() -> String) -> Svg {
    SVGS.with(|c| c.borrow_mut().entry(chave).or_insert_with(|| Svg::from_bytes(fonte().as_bytes()).expect("SVG embutido válido")).clone())
}

fn traco(caminho: &'static str, tamanho: f32, cor: Color) -> SvgView {
    let s = svg_cache(caminho, || format!(r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">{caminho}</svg>"##));
    svg(s).width(tamanho).height(tamanho).color(cor)
}

/// O SVG da marca nas cores do FeatherNotes (o mesmo vai para o menu de aplicativos).
fn pena_svg() -> String {
    include_str!("../assets/pena.svg").replace("#287846", COR_APP).replace("#72aa86", "#7fb0f0")
}

/// A pena da marca em azul, sem o quadrado de fundo.
fn pena(tamanho: f32) -> SvgView {
    let s = svg_cache("pena", || {
        let mut p = pena_svg();
        if let Some(i) = p.find("<rect id=\"fundo-arredondado\"") {
            let fim = p[i..].find("/>").map_or(i, |f| i + f + 2);
            p.replace_range(i..fim, "");
        }
        p
    });
    svg(s).width(tamanho).height(tamanho)
}

fn caixa(cor: Color, borda: Border) -> impl Fn(&Theme) -> Style {
    move |_| Style::default().background(cor).border(borda)
}

/// Cartão que flutua sobre a janela (menus, painéis, perguntas): papel, borda e sombra.
fn flutuante(c: Cores, raio: f32, sombra: f32, y: f32, blur: f32) -> impl Fn(&Theme) -> Style {
    move |_| Style::default().background(c.papel).border(Border::rounded(raio).color(c.borda, 1.0)).shadow(Shadow { color: Color::BLACK.alpha(sombra), offset: Point::new(0.0, y), blur })
}

/// Botão sem fundo que acende ao passar o mouse.
fn plano(c: Cores, vermelho: bool) -> impl Fn(&Theme, Status) -> Style {
    move |_, s| {
        let sobre = matches!(s, Status::Hovered | Status::Pressed);
        let bg = sobre.then(|| if vermelho { Color::rgb8(0xe8, 0x11, 0x23) } else { c.sobre });
        Style { background: bg.map(Into::into), border: Border::rounded(6.0), text_color: Some(if sobre && vermelho { Color::WHITE } else { c.texto }), ..Default::default() }
    }
}

fn pilula<'a>(c: Cores, rotulo: &'a str, ativo: bool, m: Msg) -> Button<'a, Msg> {
    button(text(rotulo).size(12).color(if ativo { Color::WHITE } else { c.texto })).on_press(m).padding([4u16, 10]).style(move |t, s| {
        let mut st = plano(c, false)(t, s);
        if ativo {
            st.background = Some(c.acento.into());
        }
        st
    })
}

/// Os prefixos de linha do Markdown que um atalho troca entre si.
fn prefixo(linha: &str) -> usize {
    // Recuo antes do sinal (" ## título") conta como parte do prefixo.
    let recuo = linha.len() - linha.trim_start().len();
    recuo + sinal_de_linha(&linha[recuo..])
}

fn sinal_de_linha(l: &str) -> usize {
    let titulo = l.bytes().take_while(|&b| b == b'#').count();
    if (1..=6).contains(&titulo) {
        return titulo + usize::from(l[titulo..].starts_with(' '));
    }
    for p in ["- [ ] ", "- [x] ", "- [X] ", "- ", "* ", "+ "] {
        if l.starts_with(p) {
            return p.len();
        }
    }
    let n = l.bytes().take_while(u8::is_ascii_digit).count();
    if n > 0 && (l[n..].starts_with(". ") || l[n..].starts_with(") ")) {
        return n + 2;
    }
    0
}

fn formatar(c: &Content, f: Formato) {
    let linha = |novo: String| move |l: &str| {
        let p = prefixo(l);
        // O mesmo atalho de novo tira o prefixo.
        if l[..p].trim_start() == novo { (p, String::new()) } else { (p, novo.clone()) }
    };
    match f {
        Formato::Negrito => c.wrap_selection("**", "**", prefixo),
        Formato::Italico => c.wrap_selection("*", "*", prefixo),
        Formato::Tachado => c.wrap_selection("~~", "~~", prefixo),
        // Trecho dentro de uma linha: `código`; várias linhas ou nada selecionado: um bloco ```.
        Formato::Codigo => {
            let sel = c.selection().unwrap_or_default();
            if !sel.is_empty() && !sel.contains('\n') {
                return c.wrap_selection("`", "`", prefixo);
            }
            // O bloco começa numa linha nova; vazio, o cursor fica dentro dele.
            let vazia = sel.is_empty() && c.line(c.cursor().0).is_none_or(|l| l.trim().is_empty());
            c.insert(&format!("{}```\n{}\n```\n", if vazia || !sel.is_empty() { "" } else { "\n" }, sel.trim_end_matches('\n')));
            if sel.is_empty() {
                c.go_to_line(c.cursor().0 - 2);
            }
        }
        Formato::Link => c.wrap_selection("[", "](https://)", prefixo),
        Formato::Titulo(n) => c.edit_lines(linha(format!("{} ", "#".repeat(n)))),
        Formato::Lista => c.edit_lines(linha("- ".into())),
        Formato::Numerada => c.edit_lines(linha("1. ".into())),
        Formato::Tarefa => c.edit_lines(linha("- [ ] ".into())),
        Formato::Tabela => {
            let sel = c.selection().unwrap_or_default();
            if sel.to_ascii_lowercase().contains("<table") {
                c.insert(&tabela_html(&sel));
            } else {
                // A tabela começa numa linha nova, depois de uma em branco; o que estava selecionado fica antes dela.
                let vazia = sel.is_empty() && c.line(c.cursor().0).is_none_or(|l| l.trim().is_empty());
                c.insert(&format!("{sel}{}| Coluna 1 | Coluna 2 |\n| --- | --- |\n|  |  |\n", if vazia { "" } else { "\n\n" }));
            }
        }
    }
}

/// As `<table>` de um HTML viram tabelas de Markdown; o texto em volta fica como está.
fn tabela_html(html: &str) -> String {
    // Minúsculas só no ASCII: as posições continuam as mesmas do original.
    let min = html.to_ascii_lowercase();
    let mut saida = String::new();
    let mut desde = 0;
    while let Some(a) = tag(&min, desde, &["<table"]).map(|p| p.0) {
        let z = min[a..].find("</table>").map_or(html.len(), |k| a + k + 8);
        saida.push_str(&html[desde..a]);
        saida.push_str(&linhas_da_tabela(&html[..z], &min[..z], a));
        desde = z;
    }
    saida + &html[desde..]
}

/// A próxima tag de um dos `nomes` (`<th`, e não `<thead`), com a posição e qual foi.
fn tag<'n>(min: &str, desde: usize, nomes: &[&'n str]) -> Option<(usize, &'n str)> {
    nomes
        .iter()
        .filter_map(|&n| {
            let mut i = desde;
            while let Some(k) = min[i..].find(n) {
                let p = i + k;
                if min.as_bytes().get(p + n.len()).is_none_or(|b| matches!(b, b'>' | b'/') || b.is_ascii_whitespace()) {
                    return Some((p, n));
                }
                i = p + 1;
            }
            None
        })
        .min()
}

// shortcut: tabela dentro de célula e colspan/rowspan não são entendidos; tratar se aparecerem.
fn linhas_da_tabela(html: &str, min: &str, desde: usize) -> String {
    let mut linhas: Vec<Vec<String>> = Vec::new();
    let mut i = desde;
    while let Some((p, nome)) = tag(min, i, &["<tr", "<td", "<th"]) {
        let dentro = min[p..].find('>').map_or(min.len(), |k| p + k + 1);
        if nome == "<tr" || linhas.is_empty() {
            linhas.push(Vec::new());
        }
        i = dentro;
        if nome != "<tr" {
            let fim = tag(min, dentro, &["<tr", "<td", "<th", "</tr", "</td", "</th", "</table"]).map_or(min.len(), |p| p.0);
            linhas.last_mut().expect("tem linha").push(celula(&html[dentro..fim]));
            i = fim;
        }
    }
    linhas.retain(|l| !l.is_empty());
    let colunas = linhas.iter().map(Vec::len).max().unwrap_or(0);
    if colunas == 0 {
        return html[desde..].to_owned();
    }
    let linha = |l: &[String]| format!("| {} |\n", (0..colunas).map(|k| l.get(k).map_or("", String::as_str)).collect::<Vec<_>>().join(" | "));
    let mut md = linha(&linhas[0]);
    md += &format!("|{}\n", " --- |".repeat(colunas));
    for l in &linhas[1..] {
        md += &linha(l);
    }
    md
}

/// O texto de uma célula: sem tags, com as entidades comuns e numa linha só.
fn celula(html: &str) -> String {
    let mut t = String::new();
    let mut tag: Option<String> = None;
    for ch in html.chars() {
        match (&mut tag, ch) {
            (None, '<') => tag = Some(String::new()),
            (Some(n), '>') => {
                // <br>, <p>, <div> e <li> separam palavras; <b> e <span> ficam colados ("Ca<b>fé</b>").
                let nome = n.trim_start_matches('/').chars().take_while(char::is_ascii_alphanumeric).collect::<String>().to_ascii_lowercase();
                if matches!(nome.as_str(), "br" | "p" | "div" | "li") {
                    t.push(' ');
                }
                tag = None;
            }
            (Some(n), _) => n.push(ch),
            (None, _) => t.push(ch),
        }
    }
    let t = t.replace("&nbsp;", " ").replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&#39;", "'").replace("&amp;", "&");
    t.split_whitespace().collect::<Vec<_>>().join(" ").replace('|', "\\|")
}

/// As palavras suspeitas como o editor sublinha (a dica é a de cada uma).
fn avisos(lista: Vec<alfabeto::Suspeita>) -> Vec<Warning> {
    lista.into_iter().map(|s| Warning { line: s.linha, range: s.bytes, tip: s.dica }).collect()
}

/// Como o caractere oculto aparece no rodapé.
fn nome_oculto(c: char) -> String {
    let nome = match c {
        '\u{0}' => "NUL",
        '\u{a0}' => "NBSP, espaço não separável",
        '\u{ad}' => "SHY, hífen suave",
        '\u{200b}' => "ZWSP, espaço de largura zero",
        '\u{200c}' => "ZWNJ, não-junção de largura zero",
        '\u{200d}' => "ZWJ, junção de largura zero",
        '\u{200e}' => "LRM, marca esquerda-direita",
        '\u{200f}' => "RLM, marca direita-esquerda",
        '\u{202a}' => "LRE",
        '\u{202b}' => "RLE",
        '\u{202c}' => "PDF",
        '\u{202d}' => "LRO",
        '\u{202e}' => "RLO, inverte o texto",
        '\u{202f}' => "NNBSP, espaço estreito não separável",
        '\u{2028}' => "separador de linha",
        '\u{2029}' => "separador de parágrafo",
        '\u{2060}' => "WJ, junção de palavra",
        '\u{2066}' => "LRI",
        '\u{2067}' => "RLI",
        '\u{2068}' => "FSI",
        '\u{2069}' => "PDI",
        '\u{3000}' => "espaço ideográfico",
        '\u{feff}' => "BOM, marca de ordem de bytes",
        '\u{2000}'..='\u{200a}' => "espaço tipográfico",
        _ if c.is_control() => "caractere de controle",
        _ => "",
    };
    if nome.is_empty() { format!("U+{:04X}", c as u32) } else { format!("U+{:04X} {nome}", c as u32) }
}

// ---------- Tela ----------

impl Notas {
    /// Uma linha só: a marca, as abas, o espaço de arrastar, o menu e os botões da janela.
    fn barra(&self, c: Cores) -> Element<'_, Msg> {
        let nome = row![pena(22.0), text("FeatherNotes").size(15).font(Font::SEMIBOLD).color(c.texto)].spacing(10).align(Align::Center).padding(Padding { left: 16.0, right: 18.0, ..Padding::ZERO }).height(ALTURA_BARRA);
        let arrastar = |e: Element<'static, Msg>| mouse_area(e).on_press(Msg::Arrastar).on_double_click(Msg::Maximizar);
        let botao = |icone, m, fechar| button(container(traco(icone, 15.0, c.texto)).center()).on_press(m).width(42.0).height(32.0).padding(0.0).style(plano(c, fechar));
        row![
            arrastar(if self.compacta() { Space::new(8.0, ALTURA_BARRA).into() } else { nome.into() }),
            // Abas demais são cortadas: os botões da janela nunca saem da tela.
            container(self.abas(c)).max_width(self.espaco_abas()).clip(true),
            arrastar(Space::new(Length::FILL, ALTURA_BARRA).into()),
            row![botao(ICONE_INFO, Msg::Propriedades, false), botao(ICONE_MENU, Msg::Menu, false), botao(ICONE_MINIMIZAR, Msg::Minimizar, false), botao(ICONE_MAXIMIZAR, Msg::Maximizar, false), botao(ICONE_X, Msg::Fechar, true)].spacing(2).padding(Padding { right: 8.0, ..Padding::ZERO }),
        ]
        .align(Align::Center)
        .into()
    }

    fn compacta(&self) -> bool {
        self.largura < LARGURA_COMPACTA
    }

    /// O que sobra para as abas e o "+" ao lado da marca, dos botões e de um pouco de arrastar.
    fn espaco_abas(&self) -> f32 {
        (self.largura - if self.compacta() { 8.0 } else { 175.0 } - 230.0 - 24.0).max(0.0)
    }

    fn abas(&self, c: Cores) -> Element<'_, Msg> {
        let mut linha = row![].spacing(4).align(Align::End);
        // Só as abas que cabem (56 + 4 cada, o "+" ocupa 40), com a ativa à vista: aba cortada ainda pega
        // clique e roubava o de minimizar e fechar. As outras seguem no Ctrl+Tab.
        let cabem = (((self.espaco_abas() - 40.0) / 60.0) as usize).max(1);
        let inicio = (self.ativa + 1).saturating_sub(cabem);
        let largura = ((self.espaco_abas() - 40.0) / self.abas.len().min(cabem) as f32 - 4.0).clamp(56.0, 190.0);
        for (i, aba) in self.abas.iter().enumerate().skip(inicio).take(cabem) {
            let ativa = i == self.ativa;
            // Alterada: um ponto no lugar do ×, como nos editores de código.
            let fechar: Element<'_, Msg> = if aba.alterada() { text("●").size(10).color(c.mudo).into() } else { traco(ICONE_X, 13.0, c.mudo).into() };
            let x = button(container(fechar).center()).on_press(Msg::FecharAba(aba.id)).width(22.0).height(22.0).padding(0.0).style(plano(c, false));
            let corpo = row![text(aba.nome()).size(13).color(if ativa { c.texto } else { c.mudo }).ellipsis().width(Length::FILL), x].spacing(10).align(Align::Center).padding(Padding { left: 14.0, right: 6.0, ..Padding::ZERO }).width(largura).height(34.0);
            let fundo = if ativa { c.papel } else { Color::TRANSPARENT };
            let aba_ = button(corpo).on_press(Msg::Aba(i)).padding(0.0).style(move |_, s| {
                let bg = if ativa { fundo } else if matches!(s, Status::Hovered | Status::Pressed) { c.sobre } else { fundo };
                Style { background: Some(bg.into()), border: Border { radius: [8.0, 8.0, 0.0, 0.0], ..Border::default() }, ..Default::default() }
            });
            linha = linha.push(aba_);
        }
        let mais = button(container(traco(ICONE_MAIS, 16.0, c.texto)).center()).on_press(Msg::Nova).width(32.0).height(28.0).padding(0.0).style(move |_, s| {
            let bg = if matches!(s, Status::Hovered | Status::Pressed) { c.sobre.alpha(c.sobre.a * 2.0) } else { c.sobre };
            Style { background: Some(bg.into()), border: Border::rounded(6.0), ..Default::default() }
        });
        linha.push(container(mais).padding(Padding { bottom: 3.0, left: 4.0, ..Padding::ZERO })).height(ALTURA_BARRA).into()
    }

    /// Localizar e substituir: um painel flutuante no canto, por cima do texto.
    fn busca(&self, c: Cores) -> Option<Element<'_, Msg>> {
        let b = self.busca.as_ref()?;
        fn campo<'a>(c: Cores, dica: &'a str, valor: &'a str, m: fn(String) -> Msg, foco: Option<u64>) -> Container<'a, Msg> {
            let mut t = text_input(dica, valor).on_input(m).on_submit(Msg::Proximo).size(13).padding(0.0).style(move |_, _| Style::default().text_color(c.texto));
            if let Some(f) = foco {
                t = t.autofocus(f);
            }
            container(t)
                .padding([0u16, 10])
                .width(Length::FILL)
                .height(30.0)
                .align_y(Align::Center)
                .style(caixa(c.rodape, Border::rounded(6.0).color(c.borda, 1.0)))
        }
        let botao = |rotulo, m| button(text(rotulo).size(12)).on_press(m).padding([6u16, 10]).style(plano(c, false));
        let aa = button(text("Aa").size(12).font(Font::SEMIBOLD)).on_press(Msg::Maiusculas).width(34.0).padding([6u16, 0]).style(move |t, s| {
            let mut st = plano(c, false)(t, s);
            if b.maiusculas {
                st.background = Some(c.acento.alpha(0.18).into());
            }
            st
        });
        let ab = button(text("ab").size(12).font(Font::SEMIBOLD)).on_press(Msg::Palavra).width(34.0).padding([6u16, 0]).style(move |t, s| {
            let mut st = plano(c, false)(t, s);
            if b.palavra {
                st.background = Some(c.acento.alpha(0.18).into());
            }
            st
        });
        let fechar = button(container(traco(ICONE_X, 13.0, c.mudo)).center()).on_press(Msg::Esc).width(28.0).height(28.0).padding(0.0).style(plano(c, false));
        let passo = |icone, dica, m| tooltip(button(container(traco(icone, 14.0, c.texto)).center()).on_press(m).width(28.0).height(28.0).padding(0.0).style(plano(c, false)), dica, TooltipPosition::Bottom);
        let painel = container(
            column![row![campo(c, "Localizar", &b.termo, Msg::Termo, Some(self.foco)), tooltip(aa, "Diferenciar maiúsculas", TooltipPosition::Bottom), tooltip(ab, "Palavra inteira", TooltipPosition::Bottom), passo(ICONE_ACIMA, "Anterior (Shift+F3)", Msg::Anterior), passo(ICONE_SETA, "Próximo (F3 ou Enter)", Msg::Proximo), fechar].spacing(6).align(Align::Center)]
                .push_maybe(b.trocar.then(|| row![campo(c, "Substituir por", &b.troca, Msg::Troca, None), botao("Substituir", Msg::Substituir), botao("Tudo", Msg::SubstituirTudo), Space::new(28.0, 0.0)].spacing(6).align(Align::Center)))
                .spacing(6),
        )
        .padding(8.0)
        .width((self.largura - 44.0).min(440.0))
        .style(flutuante(c, 10.0, 0.16, 6.0, 18.0));
        Some(container(painel).width(Length::FILL).align_x(Align::End).padding(Padding { top: ALTURA_BARRA + 8.0, right: 22.0, ..Padding::ZERO }).into())
    }

    /// "Ir para a linha": um campo só, no mesmo canto do localizar.
    fn ir_para(&self, c: Cores) -> Option<Element<'_, Msg>> {
        let valor = self.ir_para.as_deref()?;
        let total = self.conteudo().line_count();
        let dica = format!("Linha (1 a {total})");
        let campo = container(text_input(dica, valor).on_input(Msg::Linha).on_submit(Msg::IrParaLinha).autofocus(self.foco).size(13).padding(0.0).style(move |_, _| Style::default().text_color(c.texto)))
            .padding([0u16, 10])
            .width(Length::FILL)
            .height(30.0)
            .align_y(Align::Center)
            .style(caixa(c.rodape, Border::rounded(6.0).color(c.borda, 1.0)));
        let ir = button(text("Ir").size(12)).on_press(Msg::IrParaLinha).padding([6u16, 12]).style(plano(c, false));
        let fechar = button(container(traco(ICONE_X, 13.0, c.mudo)).center()).on_press(Msg::Esc).width(28.0).height(28.0).padding(0.0).style(plano(c, false));
        let painel = container(row![text("Ir para a linha").size(13).color(c.texto), campo, ir, fechar].spacing(8).align(Align::Center))
            .padding(8.0)
            .width(360.0)
            .style(flutuante(c, 10.0, 0.16, 6.0, 18.0));
        Some(container(painel).width(Length::FILL).align_x(Align::End).padding(Padding { top: ALTURA_BARRA + 8.0, right: 22.0, ..Padding::ZERO }).into())
    }

    /// A barrinha do Markdown: só aparece com o modo ligado.
    fn formatos(&self, c: Cores) -> Option<Element<'_, Msg>> {
        if !self.abas[self.ativa].markdown {
            return None;
        }
        // Janela estreita: botões mais justos, para a barra caber inteira.
        let largura = if self.compacta() { 28.0 } else { 34.0 };
        let b = |rotulo: &'static str, fonte: Font, f: Formato, dica: &'static str| {
            tooltip(button(container(text(rotulo).size(13).font(fonte).color(c.texto)).center()).on_press(Msg::Formatar(f)).width(largura).height(28.0).padding(0.0).style(plano(c, false)), dica, TooltipPosition::Bottom)
        };
        let icone = |caminho: &'static str, f: Formato, dica: &'static str| {
            tooltip(button(container(traco(caminho, 16.0, c.texto)).center()).on_press(Msg::Formatar(f)).width(largura).height(28.0).padding(0.0).style(plano(c, false)), dica, TooltipPosition::Bottom)
        };
        let fio = || container(Space::new(1.0, 18.0)).style(caixa(c.borda, Border::default()));
        let linha = row![
            b("H1", Font::BOLD, Formato::Titulo(1), "Título (Ctrl+1)"),
            b("H2", Font::BOLD, Formato::Titulo(2), "Subtítulo (Ctrl+2)"),
            b("H3", Font::BOLD, Formato::Titulo(3), "Título 3 (Ctrl+3)"),
            fio(),
            b("B", Font::BOLD, Formato::Negrito, "Negrito (Ctrl+B)"),
            b("I", Font::SERIF, Formato::Italico, "Itálico (Ctrl+I)"),
            b("S", Font::DEFAULT, Formato::Tachado, "Tachado (Ctrl+Shift+X)"),
            b("</>", Font::MONO, Formato::Codigo, "Código (Ctrl+E)"),
            icone(ICONE_LINK, Formato::Link, "Link (Ctrl+K)"),
            fio(),
            b("•", Font::BOLD, Formato::Lista, "Lista (Ctrl+Shift+8)"),
            b("1.", Font::DEFAULT, Formato::Numerada, "Lista numerada (Ctrl+Shift+7)"),
            icone(ICONE_TAREFA, Formato::Tarefa, "Lista de tarefas (Ctrl+Shift+9)"),
            icone(ICONE_TABELA, Formato::Tabela, "Tabela (com um <table> do HTML selecionado, converte)"),
        ]
        .spacing(2)
        .align(Align::Center)
        .padding([4u16, if self.compacta() { 6 } else { 14 }]);
        Some(container(linha).width(Length::FILL).style(caixa(c.papel, Border::default())).into())
    }

    /// A barra do JSON: arrumar o texto e, à direita, se ele é válido (clicar no erro leva à linha).
    fn barra_json(&self, c: Cores) -> Option<Element<'_, Msg>> {
        let aba = &self.abas[self.ativa];
        if !aba.json {
            return None;
        }
        let erro = lembrar(&self.erro_json, self.chave(), || json::validar(&self.conteudo().text()).err());
        let b = |rotulo: &'static str, m: Msg, dica: &'static str| tooltip(button(text(rotulo).size(13).color(c.texto)).on_press(m).padding([5u16, 10]).style(plano(c, false)), dica, TooltipPosition::Bottom);
        let estado: Element<'_, Msg> = match erro {
            None => text("JSON válido").size(12).color(Color::rgb8(0x2e, 0xa0, 0x43)).width(Length::FILL).align_x(Align::End).into(),
            // Encolhe com "…" em vez de passar da janela.
            Some(e) => button(text(format!("Linha {}, coluna {}: {}", e.linha, e.coluna, e.motivo)).size(12).color(Color::rgb8(0xe8, 0x71, 0x0a)).ellipsis().width(Length::FILL).align_x(Align::End))
                .on_press(Msg::IrALinha(e.linha))
                .width(Length::FILL)
                .padding([3u16, 8])
                .style(plano(c, false))
                .into(),
        };
        let linha = row![
            b("Formatar", Msg::ArrumarJson(false, false), "Recuo de 2 espaços, um item por linha"),
            b("Compactar", Msg::ArrumarJson(true, false), "Tudo numa linha, sem espaços"),
            b("Ordenar chaves", Msg::ArrumarJson(false, true), "Formata e põe as chaves de cada objeto em ordem alfabética"),
            estado,
        ]
        .spacing(2)
        .align(Align::Center)
        .padding([4u16, 14]);
        Some(container(linha).width(Length::FILL).style(caixa(c.papel, Border::default())).into())
    }

    fn rodape(&self, c: Cores) -> Element<'_, Msg> {
        let (ln, col) = self.conteudo().cursor();
        let aba = &self.abas[self.ativa];
        let item = |s: String| text(s).size(12).color(c.mudo);
        // Clicáveis como no GNOME: a posição abre o "Ir para a linha", o resto as propriedades.
        let clicavel = |s: String, m: Msg| button(text(s).size(12).color(c.mudo)).on_press(m).padding([3u16, 8]).style(plano(c, false));
        let conteudo = self.conteudo();
        // Cursor sobre um oculto: o nome dele (o inspetor de quem não aparece).
        let sob_cursor = conteudo.char_at_cursor().filter(|&c| is_invisible(c)).map(|c| item(nome_oculto(c)));
        let ocultos = self.prefs.invisiveis.then(|| lembrar(&self.ocultos, self.chave(), || conteudo.count_chars(is_invisible)));
        let aviso_ocultos = ocultos.filter(|&n| n > 0).map(|n| {
            let rotulo = if n == 1 { "1 caractere oculto".to_string() } else { format!("{n} caracteres ocultos") };
            button(text(rotulo).size(12).color(Color::rgb8(0xe8, 0x71, 0x0a))).on_press(Msg::ProximoOculto).padding([3u16, 8]).style(plano(c, false))
        });
        let suspeitas = self.suspeitas();
        let palavras = Self::palavras_suspeitas(&suspeitas).len();
        let aviso_suspeitas = (palavras > 0).then(|| {
            let rotulo = if palavras == 1 { "1 palavra suspeita".to_string() } else { format!("{palavras} palavras suspeitas") };
            button(text(rotulo).size(12).color(Color::rgb8(0xe8, 0x71, 0x0a))).on_press(Msg::ProximaSuspeita).padding([3u16, 8]).style(plano(c, false))
        });
        // A palavra selecionada é suspeita: quais letras estão disfarçadas.
        let selecao = conteudo.selection();
        let sob_cursor = sob_cursor.or_else(|| suspeitas.into_iter().find(|s| selecao.as_deref() == Some(&s.palavra)).map(|s| item(s.resumo)));
        // Com texto selecionado: quanto ele tem, e o clique abre o "Transformar a seleção".
        let contagem = selecao.as_deref().filter(|s| !s.is_empty()).map(|s| {
            let (p, c) = lembrar(&self.contagem_selecao, (self.chave(), s.len(), (ln, col)), || {
                let [p, _, c] = contar(s);
                (p, c)
            });
            clicavel(format!("{p} {}, {c} {} selecionados", if p == 1 { "palavra" } else { "palavras" }, if c == 1 { "caractere" } else { "caracteres" }), Msg::MenuSelecao)
        });
        let linha = row![clicavel(format!("Ln {ln}, Col {col}"), Msg::IrPara)]
            .push_maybe(contagem)
            .push_maybe((!self.compacta()).then(|| item(self.recursos.clone())))
            .push_maybe(sob_cursor)
            .push_maybe(aviso_ocultos)
            .push_maybe(aviso_suspeitas)
            // Aviso longo encolhe com "…" (inteiro no tooltip): sem isso empurrava a codificação e o tipo para fora da janela.
            .push(match &self.aviso {
                Some(a) => tooltip(text(a.as_str()).size(12).color(c.mudo).ellipsis().width(Length::FILL).align_x(Align::End), a.as_str(), TooltipPosition::Top).into(),
                None => Element::from(horizontal_space()),
            })
            .push_maybe(aba.mudou_fora.then(|| {
                let b = button(text("Mudou no disco · Recarregar").size(12).color(Color::rgb8(0xe8, 0x71, 0x0a))).on_press(Msg::Descartar).padding([3u16, 8]).style(plano(c, false));
                tooltip(b, "Troca o texto da aba pelo do disco (o que você mudou aqui se perde)", TooltipPosition::Top)
            }))
            .push_maybe(aba.acentos_quebrados.then(|| button(text("Acentos quebrados (Ã£)? Consertar").size(12).color(Color::rgb8(0xe8, 0x71, 0x0a))).on_press(Msg::ConsertarAcentos).padding([3u16, 8]).style(plano(c, false))))
            .push(clicavel(aba.cod.nome().into(), Msg::MenuCod(Some(false))))
            .push(clicavel(aba.quebra.nome().into(), Msg::Propriedades))
            .push(match (aba.markdown, aba.json) {
                _ if self.hex_ativo().is_some() => clicavel("Hex".into(), Msg::Hex(false)),
                (_, true) => clicavel("JSON".into(), Msg::Json(false)),
                (true, _) => clicavel("Markdown".into(), Msg::Json(true)),
                _ => clicavel("Texto Simples".into(), Msg::Markdown(true)),
            })
            .spacing(16)
            .align(Align::Center)
            .padding([0u16, 10])
            .width(Length::FILL)
            .height(30.0);
        container(linha).style(caixa(c.rodape, Border::default())).into()
    }

    /// O menu ☰, como o do Editor de Texto do GNOME: tema em círculos, zoom e as ações.
    fn menu(&self, c: Cores) -> Element<'_, Msg> {
        let aba = &self.abas[self.ativa];
        let item = |rotulo: &'static str, atalho: &'static str, m: Option<Msg>| {
            let cor = if m.is_some() { c.texto } else { c.mudo.alpha(0.6) };
            button(row![text(rotulo).size(13).color(cor), horizontal_space(), text(atalho).size(12).color(c.mudo)].align(Align::Center)).on_press_maybe(m).width(Length::FILL).padding([7u16, 12]).style(plano(c, false))
        };
        let separador = || container(container(Space::new(Length::FILL, 1.0)).style(caixa(c.borda, Border::default()))).padding([4u16, 0]);
        let pilula = |rotulo: &'static str, ativo: bool, m: Msg| pilula(c, rotulo, ativo, m);
        let rotulo = |s: &'static str| text(s).size(13).color(c.texto);

        let circulo = |fundo: Background, t: Tema| {
            let ativo = self.prefs.tema == t;
            let b = button(Space::new(38.0, 38.0)).on_press(Msg::Tema(t)).padding(0.0).style(move |_, s| {
                let contorno = if ativo { c.acento } else if matches!(s, Status::Hovered) { c.mudo } else { c.borda };
                Style { background: Some(fundo.clone()), border: Border::rounded(19.0).color(contorno, if ativo { 2.0 } else { 1.0 }), ..Default::default() }
            });
            let selo = ativo.then(|| container(container(traco(ICONE_CERTO, 11.0, Color::WHITE)).center().width(16.0).height(16.0).style(caixa(c.acento, Border::rounded(8.0)))).width(40.0).height(40.0).align_x(Align::End).align_y(Align::End));
            let mut st = stack![b];
            if let Some(selo) = selo {
                st = st.push(selo);
            }
            tooltip(st, match t {
                Tema::Automatico => "Seguir o sistema",
                Tema::Claro => "Claro",
                Tema::Escuro => "Escuro",
            }, TooltipPosition::Bottom)
        };
        let escuro = Color::hex("#2b2d31").expect("cor");
        let temas = row![
            horizontal_space(),
            circulo(Background::Linear { angle: std::f32::consts::FRAC_PI_4, stops: vec![(0.0, Color::WHITE), (0.5, Color::WHITE), (0.5, escuro), (1.0, escuro)] }, Tema::Automatico),
            circulo(Color::WHITE.into(), Tema::Claro),
            circulo(escuro.into(), Tema::Escuro),
            horizontal_space(),
        ]
        .spacing(26)
        .padding([8u16, 0]);
        let lupa = |icone, m| button(container(traco(icone, 17.0, c.texto)).center()).on_press(m).width(36.0).height(30.0).padding(0.0).style(plano(c, false));
        let zoom = row![
            lupa(ICONE_MENOS_ZOOM, Msg::Fonte(-1.0)),
            horizontal_space(),
            button(text(format!("{:.0}%", self.prefs.tamanho / TAMANHO_PADRAO * 100.0)).size(13).color(c.mudo)).on_press(Msg::Fonte(0.0)).padding([4u16, 8]).style(plano(c, false)),
            horizontal_space(),
            lupa(ICONE_MAIS_ZOOM, Msg::Fonte(1.0)),
        ]
        .align(Align::Center)
        .padding([0u16, 8]);
        let f = self.prefs.fonte;
        let tipo = row![rotulo("Fonte"), horizontal_space(), pilula("Mono", f == Fonte::Mono, Msg::Fonte_(Fonte::Mono)), pilula("Sem serifa", f == Fonte::Sans, Msg::Fonte_(Fonte::Sans)), pilula("Serifa", f == Fonte::Serif, Msg::Fonte_(Fonte::Serif))]
            .spacing(4)
            .align(Align::Center)
            .padding([4u16, 12]);
        let quebra = row![rotulo("Quebra de linha"), horizontal_space(), pilula(if self.prefs.quebra { "Ligada" } else { "Desligada" }, self.prefs.quebra, Msg::Quebra)].align(Align::Center).padding([4u16, 12]);
        let v = self.prefs.invisiveis;
        let invisiveis = row![rotulo("Caracteres invisíveis"), horizontal_space(), pilula(if v { "Mostrar" } else { "Esconder" }, v, Msg::Invisiveis)].align(Align::Center).padding([4u16, 12]);
        let inicio = self.linha_inicio(c);
        let atalho = cfg!(any(target_os = "linux", windows)).then(|| self.linha_atalho(c));
        let descartar = (aba.caminho.is_some() && aba.alterada()).then_some(Msg::Descartar);
        let cartao = container(
            scrollable(column![
                temas,
                separador(),
                zoom,
                separador(),
                item("Novo", "Ctrl+N", Some(Msg::Nova)),
                item("Abrir…", "Ctrl+O", Some(Msg::Abrir)),
                item("Novo post-it", "Shift+Ctrl+N", Some(Msg::NovoPostIt)),
                item("Lista de post-its", "", Some(Msg::PainelPostIts)),
                separador(),
                item("Salvar", "Ctrl+S", Some(Msg::Salvar)),
                item("Salvar como…", "Shift+Ctrl+S", Some(Msg::SalvarComo)),
                item("Descartar alterações", "", descartar),
                separador(),
                item("Localizar…", "Ctrl+F", Some(Msg::Localizar(false))),
                item("Substituir…", "Ctrl+H", Some(Msg::Localizar(true))),
                item("Ir para a linha…", "Ctrl+G", Some(Msg::IrPara)),
                item(if self.hex_ativo().is_some() { "Voltar ao texto" } else { "Ver os bytes (hex)" }, "", Some(Msg::Hex(self.hex_ativo().is_none()))),
                item("Propriedades do arquivo", "Alt+Enter", Some(Msg::Propriedades)),
                item("Tela cheia", "F11", Some(Msg::TelaCheia)),
                item("Procurar atualizações", concat!("versão ", env!("CARGO_PKG_VERSION")), Some(Msg::Atualizar)),
                item("Enviar opinião…", "", Some(Msg::Opiniao(opiniao::Msg::Abrir))),
                item("Sair", "Ctrl+Q", Some(Msg::Sair)),
                separador(),
                tipo,
                quebra,
                invisiveis,
                inicio,
            ]
            .push_maybe(atalho)
            .spacing(1),
        )
        // Janela baixa: o menu rola em vez de ser cortado embaixo.
        .height(Length::Shrink)
        .max_height((self.altura - ALTURA_BARRA - 12.0).max(120.0)),
        )
        .padding(6.0)
        .width(300.0)
        .style(flutuante(c, 12.0, 0.18, 6.0, 20.0));
        stack![mouse_area(Space::new(Length::FILL, Length::FILL)).on_press(Msg::FecharMenu), container(cartao).width(Length::FILL).align_x(Align::End).padding(Padding { top: ALTURA_BARRA, right: 140.0, ..Padding::ZERO })].into()
    }

    /// A lista de codificações: "Converter para" muda como o texto será salvo; "Reabrir com"
    /// lê de novo os bytes do arquivo de outro jeito.
    fn menu_codificacao(&self, c: Cores, reabrir: bool) -> Element<'_, Msg> {
        let atual = self.abas[self.ativa].cod;
        let item = |cod: Cod| {
            let marca = if cod == atual { "●" } else { " " };
            let m = if reabrir { Msg::Reabrir(cod) } else { Msg::Codificacao(cod) };
            button(row![text(marca).size(10).color(c.acento).width(14.0), text(cod.nome()).size(13).color(c.texto), horizontal_space()].align(Align::Center).width(Length::FILL)).on_press(m).width(Length::FILL).padding([6u16, 10]).style(plano(c, false))
        };
        let separador = || container(container(Space::new(Length::FILL, 1.0)).style(caixa(c.borda, Border::default()))).padding([4u16, 0]);
        let modo = row![pilula(c, "Converter para", !reabrir, Msg::MenuCod(Some(false))), pilula(c, "Reabrir com", reabrir, Msg::MenuCod(Some(true)))].spacing(4).padding([4u16, 6]);
        let mut lista = column![].spacing(1);
        for &cod in codificacao::PRINCIPAIS {
            lista = lista.push(item(cod));
        }
        lista = lista.push(separador()).push(
            button(row![text("Outras codificações").size(13).color(c.texto), horizontal_space(), text(if self.outras_cod { "▾" } else { "▸" }).size(12).color(c.mudo)].align(Align::Center).width(Length::FILL))
                .on_press(Msg::OutrasCod)
                .width(Length::FILL)
                .padding([6u16, 10])
                .style(plano(c, false)),
        );
        if self.outras_cod {
            for &cod in codificacao::OUTRAS {
                lista = lista.push(item(cod));
            }
        }
        let rodape = column![
            separador(),
            button(row![text("Detectar automaticamente").size(13).color(c.texto), horizontal_space()].width(Length::FILL)).on_press(Msg::Detectar).width(Length::FILL).padding([6u16, 10]).style(plano(c, false)),
        ];
        let dica = text(if reabrir { "Lê os bytes do arquivo de novo com a codificação escolhida." } else { "O texto continua igual; muda como ele será salvo." }).size(11).color(c.mudo);
        // Janela baixa: a lista rola em vez de ser cortada embaixo.
        let lista = scrollable(lista.push(rodape)).height(Length::Shrink).max_height((self.altura - ALTURA_BARRA - 110.0).max(90.0));
        let cartao = container(column![modo, container(dica).padding([0u16, 10]), separador(), lista].spacing(2))
            .padding(6.0)
            .width(300.0)
            .style(flutuante(c, 12.0, 0.18, 6.0, 20.0));
        stack![mouse_area(Space::new(Length::FILL, Length::FILL)).on_press(Msg::MenuCod(None)), container(cartao).width(Length::FILL).align_x(Align::End).padding(Padding { top: ALTURA_BARRA + 8.0, right: 16.0, ..Padding::ZERO })].into()
    }

    /// "Transformar a seleção": maiúsculas e minúsculas, e codificar ou decodificar, acima do rodapé.
    fn menu_selecao(&self, c: Cores) -> Element<'_, Msg> {
        use transformar::Jeito;
        let caixa_alta = row![text("Letras").size(13).color(c.texto), horizontal_space()]
            .push(pilula(c, Jeito::Maiusculas.nome(), false, Msg::Transformar(Jeito::Maiusculas, false)))
            .push(pilula(c, Jeito::Minusculas.nome(), false, Msg::Transformar(Jeito::Minusculas, false)))
            .push(pilula(c, Jeito::Iniciais.nome(), false, Msg::Transformar(Jeito::Iniciais, false)))
            .spacing(4)
            .align(Align::Center)
            .padding([4u16, 10]);
        let mut lista = column![container(text("Transformar a seleção").size(13).font(Font::SEMIBOLD).color(c.texto)).padding([4u16, 10]), caixa_alta].spacing(2);
        for j in [Jeito::Base64, Jeito::Url, Jeito::Html, Jeito::Escapes] {
            lista = lista.push(row![text(j.nome()).size(13).color(c.texto), horizontal_space(), pilula(c, "Codificar", false, Msg::Transformar(j, false)), pilula(c, "Decodificar", false, Msg::Transformar(j, true))].spacing(4).align(Align::Center).padding([4u16, 10]));
        }
        let dica = text("Tudo no computador, sem mandar para um site. Ctrl+Z desfaz.").size(11).color(c.mudo);
        // Na janela mínima só cabem os botões.
        let cartao = container(lista.push_maybe((self.altura >= 290.0).then(|| container(dica).padding([4u16, 10])))).padding(10.0).width(340.0).style(flutuante(c, 12.0, 0.18, 6.0, 20.0));
        stack![mouse_area(Space::new(Length::FILL, Length::FILL)).on_press(Msg::MenuSelecao), container(cartao).width(Length::FILL).height(Length::FILL).align_y(Align::End).padding(Padding { bottom: 36.0, left: 70.0, ..Padding::ZERO })].into()
    }

    /// Propriedades do arquivo, num painel à direita (como o ⓘ do Editor de Texto do GNOME).
    fn propriedades(&self, c: Cores) -> Element<'_, Msg> {
        let aba = &self.abas[self.ativa];
        let conteudo = self.conteudo();
        // Contar o texto inteiro só quando ele muda, não a cada quadro.
        let [linhas, palavras, sem_espaco, todos] = lembrar(&self.estatisticas, self.chave(), || {
            let [palavras, sem_espaco, todos] = contar(&conteudo.text());
            [conteudo.line_count(), palavras, sem_espaco, todos]
        });
        let campo = |titulo: &'static str, valor: String| column![text(titulo).size(11).color(c.mudo), text(valor).size(13).color(c.texto)].spacing(3).padding([10u16, 14]).width(Length::FILL);
        let linha = || container(Space::new(Length::FILL, 1.0)).style(caixa(c.borda, Border::default()));
        let cartao = |filhos: Vec<Element<'static, Msg>>| container(column(filhos)).width(Length::FILL).style(caixa(c.papel, Border::rounded(10.0).color(c.borda, 1.0)));
        let local = aba.caminho.as_ref().and_then(|p| p.parent()).map_or("Ainda não salvo".into(), |p| p.display().to_string());
        let pasta = aba.caminho.is_some().then(|| tooltip(button(container(traco(ICONE_PASTA, 16.0, c.texto)).center()).on_press(Msg::AbrirPasta).width(30.0).height(30.0).padding(0.0).style(plano(c, false)), "Abrir a pasta", TooltipPosition::Bottom));
        let arquivo = cartao(vec![
            campo("Nome do arquivo", aba.nome()).into(),
            linha().into(),
            row![campo("Local", local)].push_maybe(pasta).align(Align::Center).padding(Padding { right: 8.0, ..Padding::ZERO }).into(),
            linha().into(),
            // O nome em cima: ao lado, os quatro botões não cabem na largura do painel.
            column![text("Tipo").size(11).color(c.mudo), row![
                pilula(c, "Texto", !aba.markdown && !aba.json, Msg::Markdown(false)),
                pilula(c, "Markdown", aba.markdown, Msg::Markdown(true)),
                pilula(c, "JSON", aba.json, Msg::Json(true)),
                pilula(c, "Hex", self.hex_ativo().is_some(), Msg::Hex(true)),
            ]
            .spacing(4)]
            .spacing(6)
            .width(Length::FILL)
            .padding([10u16, 14])
            .into(),
            linha().into(),
            row![
                text("Codificação").size(13).color(c.texto),
                horizontal_space(),
                button(row![text(aba.cod.nome()).size(13).color(c.texto), traco(ICONE_SETA, 14.0, c.mudo)].spacing(6).align(Align::Center)).on_press(Msg::MenuCod(Some(false))).padding([5u16, 10]).style(plano(c, false)),
            ]
            .align(Align::Center)
            .padding([6u16, 14])
            .into(),
            linha().into(),
            row![
                text("Quebra de linha").size(13).color(c.texto),
                horizontal_space(),
                pilula(c, "LF", aba.quebra == Quebra::Lf, Msg::QuebraLinha(Quebra::Lf)),
                pilula(c, "CRLF", aba.quebra == Quebra::Crlf, Msg::QuebraLinha(Quebra::Crlf)),
                pilula(c, "CR", aba.quebra == Quebra::Cr, Msg::QuebraLinha(Quebra::Cr)),
            ]
            .spacing(4)
            .align(Align::Center)
            .padding([10u16, 14])
            .into(),
        ]);
        let numero = |n: usize| n.to_string();
        let estatisticas = cartao(vec![
            campo("Linhas", numero(linhas)).into(),
            linha().into(),
            campo("Palavras", numero(palavras)).into(),
            linha().into(),
            campo("Caracteres, sem espaços", numero(sem_espaco)).into(),
            linha().into(),
            campo("Todos os caracteres", numero(todos)).into(),
        ]);
        let painel = column![arquivo, text("Estatísticas").size(14).font(Font::SEMIBOLD).color(c.texto), estatisticas].spacing(14).padding(16.0).width(Length::FILL);
        row![container(Space::new(1.0, Length::FILL)).style(caixa(c.borda, Border::default())), container(scrollable(painel)).width(320.0).height(Length::FILL).style(caixa(c.rodape, Border::default()))].into()
    }

    fn confirmacao(&self, c: Cores, id: u64) -> Element<'_, Msg> {
        let nome = self.abas.iter().find(|a| a.id == id).map_or_else(String::new, Aba::nome);
        let botao = |rotulo, m, principal: bool| {
            button(text(rotulo).size(13).color(if principal { Color::WHITE } else { c.texto })).on_press(Msg::Confirmar(m)).padding([7u16, 16]).style(move |t, s| {
                let mut st = plano(c, false)(t, s);
                if principal {
                    st.background = Some(c.acento.into());
                }
                st
            })
        };
        let cartao = container(
            column![
                text(format!("Salvar as alterações em “{nome}”?")).size(15).font(Font::SEMIBOLD).color(c.texto),
                text("Se não salvar, o que mudou desde a última vez se perde.").size(13).color(c.mudo),
                row![horizontal_space(), botao("Cancelar", Resposta::Cancelar, false), botao("Não salvar", Resposta::Descartar, false), botao("Salvar", Resposta::Salvar, true)].spacing(8),
            ]
            .spacing(14),
        )
        .padding(20.0)
        .width(440.0)
        .style(flutuante(c, 12.0, 0.25, 10.0, 30.0));
        let veu = container(Space::new(Length::FILL, Length::FILL)).style(caixa(Color::BLACK.alpha(0.25), Border::rounded(RAIO_JANELA)));
        stack![mouse_area(veu).on_press(Msg::Confirmar(Resposta::Cancelar)), container(cartao).width(Length::FILL).height(Length::FILL).center()].into()
    }

    fn linha_inicio(&self, c: Cores) -> Row<'_, Msg> {
        let v = self.inicio_sistema;
        row![text("Abrir ao iniciar o sistema").size(13).color(c.texto), horizontal_space(), pilula(c, if v { "Ligado" } else { "Desligado" }, v, Msg::IniciarComSistema(!v))].align(Align::Center).padding([4u16, 12])
    }

    fn linha_atalho(&self, c: Cores) -> Row<'_, Msg> {
        let v = self.atalho_postit;
        let rotulo = column![text("Atalho para novo post-it").size(13).color(c.texto), text(arquivo::ATALHO_POSTIT).size(11).color(c.mudo)];
        row![rotulo, horizontal_space(), pilula(c, if v { "Ligado" } else { "Desligado" }, v, Msg::AtalhoPostIt(!v))].align(Align::Center).padding([4u16, 12])
    }

    /// A configuração inicial: só na primeira vez que o app abre.
    fn boas_vindas(&self, c: Cores) -> Element<'_, Msg> {
        let pronto = button(text("Pronto").size(13).color(Color::WHITE)).on_press(Msg::Configurado).padding([7u16, 18]).style(move |t, s| {
            let mut st = plano(c, false)(t, s);
            st.background = Some(c.acento.into());
            st
        });
        let cartao = container(
            column![
                row![pena(24.0), text("Configuração inicial").size(16).font(Font::SEMIBOLD).color(c.texto)].spacing(10).align(Align::Center),
                text("Os post-its que estavam abertos voltam junto quando o FeatherNotes abre.").size(13).color(c.mudo),
                column![self.linha_inicio(c)].push_maybe(cfg!(any(target_os = "linux", windows)).then(|| self.linha_atalho(c))).spacing(4),
                row![text("Dá para mudar depois no menu ☰.").size(12).color(c.mudo), horizontal_space(), pronto].align(Align::Center),
            ]
            .spacing(14),
        )
        .padding(22.0)
        .width(440.0)
        .style(flutuante(c, 12.0, 0.25, 10.0, 30.0));
        let veu = container(Space::new(Length::FILL, Length::FILL)).style(caixa(Color::BLACK.alpha(0.25), Border::rounded(RAIO_JANELA)));
        // O véu não fecha: só o "Pronto".
        stack![mouse_area(veu), container(cartao).width(Length::FILL).height(Length::FILL).center()].into()
    }

    fn alcas(&self) -> Element<'_, Msg> {
        let alca = |w: Length, h: Length, d: ResizeDirection, i: CursorIcon| mouse_area(Space::new(w, h)).on_press(Msg::Puxar(d)).cursor_icon(i);
        stack![
            container(alca(Length::Fixed(5.0), Length::FILL, ResizeDirection::East, CursorIcon::EResize)).width(Length::FILL).height(Length::FILL).align_x(Align::End),
            container(alca(Length::Fixed(5.0), Length::FILL, ResizeDirection::West, CursorIcon::WResize)).width(Length::FILL).height(Length::FILL),
            container(alca(Length::FILL, Length::Fixed(5.0), ResizeDirection::South, CursorIcon::SResize)).width(Length::FILL).height(Length::FILL).align_y(Align::End),
            container(alca(Length::FILL, Length::Fixed(4.0), ResizeDirection::North, CursorIcon::NResize)).width(Length::FILL).height(Length::FILL),
            container(alca(Length::Fixed(14.0), Length::Fixed(14.0), ResizeDirection::SouthEast, CursorIcon::SeResize)).width(Length::FILL).height(Length::FILL).align_x(Align::End).align_y(Align::End),
        ]
        .into()
    }
}

impl App for Notas {
    type Msg = Msg;

    fn update(&mut self, msg: Msg) -> Task<Msg> {
        match msg {
            Msg::Mudou => return self.mudou(),
            Msg::Tamanho(t) => {
                (self.largura, self.altura) = (t.width, t.height);
                #[cfg(windows)]
                return self.update(Msg::Recortar(WindowId::MAIN));
            }
            #[cfg(windows)]
            Msg::Nenhum => {}
            #[cfg(windows)]
            Msg::Recortar(id) => return Task::window_handle(id, |h| {
                cantos::recortar(h, RAIO_JANELA);
                Msg::Nenhum
            }),
            Msg::MenuCod(m) => self.menu_cod = m,
            Msg::OutrasCod => self.outras_cod = !self.outras_cod,
            Msg::MenuSelecao => self.menu_selecao = !self.menu_selecao,
            Msg::Transformar(jeito, decodificar) => {
                self.menu_selecao = false;
                let c = self.conteudo();
                let Some(sel) = c.selection().filter(|s| !s.is_empty()) else {
                    self.aviso = Some("Selecione o texto que quer transformar".into());
                    return Task::none();
                };
                match transformar::aplicar(&sel, jeito, decodificar) {
                    Ok(novo) => {
                        c.insert(&novo);
                        self.foco += 1;
                        return self.mudou();
                    }
                    Err(motivo) => self.aviso = Some(format!("Não decodificou: {motivo}")),
                }
            }
            Msg::Reabrir(cod) => {
                self.menu_cod = None;
                self.reabrir(Some(cod));
            }
            Msg::Detectar => {
                self.menu_cod = None;
                self.reabrir(None);
            }
            Msg::ConsertarAcentos => {
                let aba = &mut self.abas[self.ativa];
                aba.acentos_quebrados = false;
                if let Some(c) = &aba.conteudo {
                    c.map_lines(|l| codificacao::consertar_acentos(l).unwrap_or_else(|| l.to_owned()));
                }
                return self.mudou();
            }
            Msg::Medir => {
                let agora = consumo::tempos_de_cpu();
                let cpu = match (agora, self.cpu_antes) {
                    (Some((p, t)), Some((p0, t0))) => format!(" · CPU {:.1}%", (p.saturating_sub(p0) as f32 / t.saturating_sub(t0).max(1) as f32 * 100.0).clamp(0.0, 100.0)).replace('.', ","),
                    _ => String::new(),
                };
                self.cpu_antes = agora;
                self.recursos = format!("RAM {} MB{cpu}", consumo::rss_kb().unwrap_or(0).div_ceil(1024));
            }
            Msg::Disco => self.conferir_disco(),
            Msg::Fonte_(f) => self.mudar_prefs(|p| p.fonte = f),
            Msg::Hex(ligar) => {
                self.hex = ligar.then(|| {
                    let aba = &self.abas[self.ativa];
                    // Os bytes do disco se a aba é igual a ele; senão, o texto como seria salvo.
                    let bytes = match &aba.caminho {
                        Some(p) if !aba.alterada() => ler_arquivo(p).ok(),
                        _ => None,
                    }
                    .unwrap_or_else(|| aba.cod.gravar(&self.conteudo().text()).unwrap_or_else(|_| self.conteudo().text().into_bytes()));
                    (aba.id, Content::with_text(&transformar::hex_dump(&bytes, MAIOR_HEX)))
                });
            }
            Msg::Markdown(m) => {
                self.hex = None;
                let aba = &mut self.abas[self.ativa];
                aba.markdown = m;
                aba.json = false;
                self.guardar_sessao();
            }
            Msg::Json(j) => {
                self.hex = None;
                let aba = &mut self.abas[self.ativa];
                aba.json = j;
                aba.markdown &= !j;
                self.guardar_sessao();
            }
            Msg::IrALinha(n) => {
                self.conteudo().go_to_line(n);
                self.foco += 1;
            }
            Msg::ArrumarJson(compacto, ordenar) => {
                let aba = &mut self.abas[self.ativa];
                let Some(c) = &aba.conteudo else { return Task::none() };
                match json::reescrever(&c.text(), compacto, ordenar) {
                    Ok(novo) => {
                        c.set_text(&novo);
                        self.foco += 1;
                        return self.mudou();
                    }
                    Err(e) => {
                        c.go_to_line(e.linha);
                        self.foco += 1;
                        self.aviso = Some(format!("JSON inválido na linha {}: {}", e.linha, e.motivo));
                    }
                }
            }
            Msg::Formatar(f) => {
                formatar(self.conteudo(), f);
                return self.mudou();
            }
            Msg::Invisiveis => self.mudar_prefs(|p| p.invisiveis = !p.invisiveis),
            Msg::ProximoOculto => {
                self.conteudo().find_char(is_invisible);
            }
            // Uma palavra diferente por clique, a partir da que está selecionada.
            Msg::ProximaSuspeita => {
                let lista = Self::palavras_suspeitas(&self.suspeitas());
                let atual = self.conteudo().selection();
                let depois = atual.and_then(|a| lista.iter().position(|p| *p == a)).map_or(0, |i| i + 1);
                if let Some(p) = lista.get(depois % lista.len().max(1)) {
                    self.conteudo().find_next(p, true);
                }
            }
            Msg::IrPara => {
                self.menu = false;
                self.ir_para = Some(String::new());
                self.foco += 1;
            }
            Msg::Linha(t) => self.ir_para = Some(t.chars().filter(char::is_ascii_digit).collect()),
            Msg::IrParaLinha => {
                if let Some(n) = self.ir_para.take().and_then(|t| t.parse().ok()) {
                    self.conteudo().go_to_line(n);
                }
                self.foco += 1;
            }
            Msg::Atualizar => {
                self.menu = false;
                // shortcut: não baixa nada sozinho; abre o launcher (ele atualiza) ou a página da última versão. Baixar e instalar aqui quando o Notes puder usar a rede.
                if std::process::Command::new("featherlauncher").spawn().is_err() {
                    let _ = abrir_no_sistema("https://github.com/feather-works/feathernotes/releases/latest");
                }
            }
            Msg::Opiniao(opiniao::Msg::Abrir) => {
                self.menu = false;
                self.opiniao = Some(Default::default());
                self.foco += 1;
            }
            Msg::Opiniao(m) => {
                let Some(o) = &mut self.opiniao else { return Task::none() };
                match o.atualizar(m) {
                    opiniao::Acao::Nada => {}
                    // A janela fica aberta: sem programa de e-mail o sistema não avisa, e o texto ainda dá para copiar.
                    opiniao::Acao::Abrir(url) => o.recado = Some(match abrir_no_sistema(&url) {
                        Ok(()) if o.nao_coube() => "O texto não coube inteiro no rascunho. Use “Copiar texto” e cole no lugar.".into(),
                        Ok(()) => "Rascunho aberto. Se nada apareceu, use “Copiar texto”.".into(),
                        Err(e) => format!("Não abriu: {e}. Use “Copiar texto”."),
                    }),
                    opiniao::Acao::Copiar(t) => {
                        o.recado = Some(format!("Texto copiado. O endereço é {}.", opiniao::CONTATO));
                        return Task::write_clipboard(t);
                    }
                    opiniao::Acao::Fechar => return self.update(Msg::Esc),
                }
            }
            Msg::Propriedades => {
                self.menu = false;
                self.propriedades = !self.propriedades;
            }
            Msg::Codificacao(cod) => {
                self.menu_cod = None;
                let aba = &mut self.abas[self.ativa];
                if aba.cod != cod {
                    aba.cod = cod;
                    aba.salvo = None;
                    // Avisar já, não só ao salvar.
                    if let Some(Err(f)) = aba.conteudo.as_ref().map(|c| cod.gravar(&c.text())) {
                        self.aviso = Some(format!("{} caractere(s) não cabem em {}: o arquivo não salva assim", f.len(), cod.nome()));
                    }
                    // A escolha vai já para a sessão: se o app cair antes, ela não some.
                    self.guardar_sessao();
                }
            }
            Msg::QuebraLinha(q) => {
                let aba = &mut self.abas[self.ativa];
                if aba.quebra != q || !aba.converter {
                    aba.quebra = q;
                    aba.converter = true;
                    aba.salvo = None;
                    self.guardar_sessao();
                }
            }
            Msg::AbrirLink(url) => {
                // Só da web e e-mail: um "file://" ou um programa no link não abrem com um clique.
                let minusculo = url.to_ascii_lowercase();
                if !["http://", "https://", "mailto:"].iter().any(|p| minusculo.starts_with(p)) {
                    self.aviso = Some(format!("Não abre este tipo de link: {url}"));
                } else {
                    if let Err(e) = abrir_no_sistema(&url) {
                        self.aviso = Some(format!("Não abriu o link: {e}"));
                    }
                }
            }
            Msg::AbrirPasta => {
                if let Some(pasta) = self.abas[self.ativa].caminho.as_ref().and_then(|p| p.parent()) {
                    if let Err(e) = abrir_no_sistema(pasta) {
                        self.aviso = Some(format!("Não abriu a pasta: {e}"));
                    }
                }
            }
            Msg::Descartar => {
                self.menu = false;
                let aba = &mut self.abas[self.ativa];
                let _ = std::fs::remove_file(arquivo::recuperacao(aba.id));
                aba.conteudo = None;
                aba.converter = false;
                self.carregar(self.ativa);
                self.guardar_sessao();
            }
            Msg::TelaCheia => {
                self.menu = false;
                return Task::window(WindowCmd::ToggleFullscreen);
            }
            Msg::Copiar => {
                self.copia_agendada = false;
                self.guardar_sessao();
            }
            Msg::Aba(i) => {
                self.ativar(i);
                self.guardar_sessao();
            }
            Msg::ProximaAba => {
                self.ativar((self.ativa + 1) % self.abas.len());
                self.guardar_sessao();
            }
            Msg::Nova => {
                self.menu = false;
                self.nova_aba(None);
                self.guardar_sessao();
            }
            Msg::FecharAba(id) => {
                let alterada = self.abas.iter().find(|a| a.id == id).is_some_and(Aba::alterada);
                if alterada {
                    // Precisa do texto na tela para salvar.
                    if let Some(i) = self.abas.iter().position(|a| a.id == id) {
                        self.ativar(i);
                    }
                    self.confirmar = Some(id);
                } else {
                    self.fechar_aba(id);
                }
            }
            Msg::Confirmar(r) => {
                let Some(id) = self.confirmar.take() else { return Task::none() };
                match r {
                    Resposta::Salvar => return self.salvar_aba(id, false, true),
                    Resposta::Descartar => self.fechar_aba(id),
                    Resposta::Cancelar => {}
                }
            }
            Msg::Abrir => {
                self.menu = false;
                let pasta = self.abas[self.ativa].caminho.as_ref().and_then(|p| p.parent()).map(|p| p.to_path_buf()).or_else(dirs::document_dir);
                return Task::perform(
                    async move {
                        let todos: Vec<&str> = FORMATOS.iter().flat_map(|(_, e)| e.iter().copied()).collect();
                        let mut d = rfd::AsyncFileDialog::new().add_filter("Todos os textos", &todos);
                        for (rotulo, exts) in FORMATOS {
                            d = d.add_filter(*rotulo, exts);
                        }
                        d = d.add_filter("Todos os arquivos", &["*"]);
                        if let Some(p) = pasta {
                            d = d.set_directory(p);
                        }
                        d.pick_files().await.unwrap_or_default().into_iter().map(|f| f.path().to_path_buf()).collect()
                    },
                    Msg::Abertos,
                );
            }
            Msg::Abertos(caminhos) => {
                for p in caminhos {
                    match self.abas.iter().position(|a| a.caminho.as_ref() == Some(&p)) {
                        Some(i) => self.ativar(i),
                        None => {
                            // Só a aba vazia de quando o app abriu: o arquivo toma o lugar dela.
                            let aba = &self.abas[self.ativa];
                            if self.abas.len() == 1 && aba.caminho.is_none() && !aba.alterada() && aba.conteudo.as_ref().is_some_and(|c| c.text().is_empty()) {
                                self.abas[0] = Aba::nova(aba.id, Some(p));
                                self.ativar(0);
                            } else {
                                self.nova_aba(Some(p));
                            }
                        }
                    }
                }
                self.guardar_sessao();
            }
            Msg::Salvar => {
                self.menu = false;
                return self.salvar_aba(self.abas[self.ativa].id, false, false);
            }
            Msg::SalvarComo => {
                self.menu = false;
                return self.salvar_aba(self.abas[self.ativa].id, true, false);
            }
            Msg::SalvarEm(id, Some(p), fechar) => {
                if self.salvar(id, p) && fechar {
                    self.fechar_aba(id);
                }
            }
            Msg::SalvarEm(_, None, _) => {}
            Msg::Menu => self.menu = !self.menu,
            Msg::FecharMenu => self.menu = false,
            Msg::Fonte(d) => self.mudar_prefs(|p| p.tamanho = if d == 0.0 { TAMANHO_PADRAO } else { (p.tamanho + d).clamp(8.0, 48.0) }),
            Msg::Quebra => self.mudar_prefs(|p| p.quebra = !p.quebra),
            Msg::Tema(t) => {
                self.mudar_prefs(|p| p.tema = t);
                // Só aqui: no automático, perguntar ao sistema custa um processo (gsettings), e o zoom com Ctrl+roda passa por `mudar_prefs` a cada passo.
                self.escuro = escuro(t);
            }
            Msg::Localizar(trocar) => {
                self.menu = false;
                // A palavra selecionada já vem no campo, como nos outros editores.
                let sel = self.conteudo().selection().filter(|s| !s.contains('\n') && s.len() < 200);
                let b = self.busca.get_or_insert_with(Busca::default);
                b.trocar = trocar;
                if let Some(s) = sel {
                    b.termo = s;
                }
                self.ir_para = None;
                self.foco += 1;
            }
            Msg::Termo(t) => {
                if let Some(b) = &mut self.busca {
                    b.termo = t;
                }
            }
            Msg::Troca(t) => {
                if let Some(b) = &mut self.busca {
                    b.troca = t;
                }
            }
            Msg::Maiusculas => {
                if let Some(b) = &mut self.busca {
                    b.maiusculas = !b.maiusculas;
                }
            }
            Msg::MoverLinha(desce) => {
                if self.conteudo().move_lines(desce) {
                    return self.mudou();
                }
            }
            Msg::DuplicarLinha => {
                self.conteudo().duplicate_lines();
                return self.mudou();
            }
            Msg::Palavra => {
                if let Some(b) = &mut self.busca {
                    b.palavra = !b.palavra;
                }
            }
            Msg::Proximo | Msg::Anterior | Msg::Substituir | Msg::SubstituirTudo => {
                let Some(b) = &self.busca else { return Task::none() };
                if b.termo.is_empty() {
                    return Task::none();
                }
                let c = self.conteudo();
                let antes = c.version();
                let aviso = match msg {
                    _ if b.palavra => {
                        let n = match msg {
                            Msg::SubstituirTudo => {
                                let n = std::cell::Cell::new(0);
                                c.map_lines(|l| {
                                    let (novo, k) = trocar_palavras(l, &b.termo, &b.troca, b.maiusculas);
                                    n.set(n.get() + k);
                                    novo
                                });
                                n.get()
                            }
                            Msg::Substituir => {
                                if selecao_eh_palavra(c, &b.termo, b.maiusculas) {
                                    c.insert(&b.troca);
                                }
                                usize::from(achar_palavra_inteira(c, &b.termo, b.maiusculas, false))
                            }
                            _ => usize::from(achar_palavra_inteira(c, &b.termo, b.maiusculas, matches!(msg, Msg::Anterior))),
                        };
                        match (msg, n) {
                            (_, 0) => Some("Não encontrado".into()),
                            (Msg::SubstituirTudo, 1) => Some("1 substituição".into()),
                            (Msg::SubstituirTudo, n) => Some(format!("{n} substituições")),
                            _ => None,
                        }
                    }
                    Msg::SubstituirTudo => Some(match c.replace_all(&b.termo, &b.troca, b.maiusculas) {
                        0 => "Não encontrado".into(),
                        1 => "1 substituição".into(),
                        n => format!("{n} substituições"),
                    }),
                    Msg::Substituir => (!c.replace_next(&b.termo, &b.troca, b.maiusculas)).then(|| "Não encontrado".into()),
                    Msg::Anterior => (!c.find_previous(&b.termo, b.maiusculas)).then(|| "Não encontrado".into()),
                    _ => (!c.find_next(&b.termo, b.maiusculas)).then(|| "Não encontrado".into()),
                };
                let mudou = c.version() != antes;
                let t = if mudou { self.mudou() } else { Task::none() };
                self.aviso = aviso;
                return t;
            }
            Msg::Esc => {
                // Janela estreita: o painel por cima do editor também fecha com Esc.
                let painel = self.compacta() && (self.propriedades || self.painel_postits);
                if self.opiniao.take().is_none() && self.confirmar.take().is_none() && !std::mem::take(&mut self.menu) && self.menu_cod.take().is_none() && !std::mem::take(&mut self.menu_selecao) && self.ir_para.take().is_none() && self.busca.take().is_none() && painel {
                    (self.propriedades, self.painel_postits) = (false, false);
                }
                self.foco += 1;
            }
            Msg::Arrastar => return Task::window(WindowCmd::Drag),
            Msg::Puxar(d) => return Task::window(WindowCmd::DragResize(d)),
            Msg::Minimizar => return Task::window(WindowCmd::Minimize),
            Msg::Maximizar => return Task::window(WindowCmd::ToggleMaximize),
            Msg::Pedido(p) => match p.as_str() {
                "postit" => return self.update(Msg::NovoPostIt),
                "trocar" => return self.update(Msg::Sair),
                _ if p.starts_with("abrirx\0") => {
                    let _ = self.update(Msg::Abertos(p.split('\0').skip(1).filter_map(instancia::caminho_de_hex).collect()));
                    return self.update(Msg::MostrarPrincipal);
                }
                // Das versões até a 0.1.14: o caminho em texto.
                _ if p.starts_with("abrir\0") => {
                    let _ = self.update(Msg::Abertos(p.split('\0').skip(1).map(PathBuf::from).collect()));
                    return self.update(Msg::MostrarPrincipal);
                }
                _ => return self.update(Msg::MostrarPrincipal),
            },
            Msg::IniciarComSistema(ligar) => {
                match arquivo::iniciar_com_sistema(ligar) {
                    Ok(()) => self.inicio_sistema = ligar,
                    Err(e) => self.aviso = Some(format!("Não deu para mudar o início com o sistema: {e}")),
                }
            }
            #[cfg(windows)]
            Msg::AtalhoPostIt(ligar) => {
                let escuta = if ligar { atalho_windows::ligar().map(Some) } else { Ok(atalho_windows::desligar()).map(|_| None) };
                match escuta {
                    Ok(fluxo) => {
                        self.atalho_postit = ligar;
                        self.mudar_prefs(|p| p.atalho = ligar);
                        return fluxo.map_or_else(Task::none, |f| Task::run(f, |_| Msg::NovoPostIt));
                    }
                    Err(e) => self.aviso = Some(format!("Não deu para ligar o {}: {e}", arquivo::ATALHO_POSTIT)),
                }
            }
            #[cfg(not(windows))]
            Msg::AtalhoPostIt(ligar) => match arquivo::atalho_postit(ligar) {
                Ok(()) => self.atalho_postit = ligar,
                Err(e) => self.aviso = Some(format!("Não deu para mudar o atalho: {e}")),
            },
            Msg::Configurado => self.mudar_prefs(|p| p.configurado = true),
            Msg::NovoPostIt => return self.novo_postit(""),
            Msg::PostItDaSelecao => {
                let texto = self.conteudo().selection().unwrap_or_default();
                return self.novo_postit(&texto);
            }
            Msg::ReabrirFechada => {
                if let Some(p) = self.fechadas.pop() {
                    return self.update(Msg::Abertos(vec![p]));
                }
            }
            Msg::DataHora => {
                self.conteudo().insert(&hora::local(hora::agora()).texto());
                return self.mudou();
            }
            Msg::MostrarPostIts => {
                self.menu = false;
                let fechados: Vec<usize> = (0..self.postits.len()).filter(|&i| !self.postits[i].aberto && !self.postits[i].excluido).collect();
                let t = Task::batch(fechados.into_iter().map(|i| self.abrir_postit(i)).collect::<Vec<_>>());
                self.guardar_postits();
                return t;
            }
            Msg::PostItMudou => return self.agendar_copia(),
            Msg::PostItCor(id) => {
                if let Some(p) = self.postits.iter_mut().find(|p| p.id == id) {
                    p.cor = (p.cor + 1) % CORES_POSTIT.len();
                }
                self.guardar_postits();
            }
            Msg::PostItFixar(id) => {
                let Some(p) = self.postits.iter_mut().find(|p| p.id == id) else { return Task::none() };
                p.fixo = !p.fixo;
                let nivel = if p.fixo { WindowLevel::AlwaysOnBottom } else { WindowLevel::Normal };
                self.guardar_postits();
                return Task::window_of(WindowId(id), WindowCmd::Level(nivel));
            }
            Msg::PostItArrastar(id) => return Task::window_of(WindowId(id), WindowCmd::Drag),
            Msg::PostItPuxar(id, d) => return Task::window_of(WindowId(id), WindowCmd::DragResize(d)),
            Msg::PostItFechar(id) => {
                let Some(p) = self.postits.iter_mut().find(|p| p.id == id) else { return Task::none() };
                if !p.conteudo.text().trim().is_empty() {
                    p.confirmar = true;
                    return Task::none();
                }
                self.postit_fechou(id, false);
                return Task::window_of(WindowId(id), WindowCmd::Close);
            }
            Msg::PostItResposta(id, r) => {
                if let Some(p) = self.postits.iter_mut().find(|p| p.id == id) {
                    p.confirmar = false;
                }
                let Some(excluir) = r else { return Task::none() };
                self.postit_fechou(id, excluir);
                return Task::window_of(WindowId(id), WindowCmd::Close);
            }
            Msg::PostItMoveu(id, ponto) => {
                if let Some(p) = self.postits.iter_mut().find(|p| p.id == id) {
                    p.posicao = Some(ponto);
                }
                return self.agendar_copia();
            }
            Msg::PainelPostIts => {
                self.menu = false;
                self.painel_postits = !self.painel_postits;
            }
            Msg::AbrirPostIt(id) => {
                let Some(i) = self.postits.iter().position(|p| p.id == id) else { return Task::none() };
                if self.postits[i].aberto {
                    return Task::window_of(WindowId(id), WindowCmd::Focus);
                }
                let t = self.abrir_postit(i);
                self.guardar_postits();
                return t;
            }
            Msg::RestaurarPostIt(id) => {
                if let Some(p) = self.postits.iter_mut().find(|p| p.id == id) {
                    p.excluido = false;
                }
                self.guardar_postits();
            }
            Msg::ApagarPostIt(id) => {
                if let Some(i) = self.postits.iter().position(|p| p.id == id && p.excluido) {
                    self.apagar_postit(i);
                }
                self.guardar_postits();
            }
            Msg::MostrarPrincipal => return Task::batch([Task::open_window(WindowId::MAIN, janela_principal(false)), Task::window(WindowCmd::Focus)].into_iter().chain(recortar(WindowId::MAIN))),
            Msg::Sair => {
                self.guardar_sessao();
                return Task::window(WindowCmd::Exit);
            }
            Msg::Fechar => {
                // O que não foi salvo fica na recuperação e volta na próxima vez.
                self.guardar_sessao();
                return Task::window(WindowCmd::Close);
            }
        }
        Task::none()
    }

    /// O post-it é papel colorido nos dois temas: o que ele desenha com o tema (seleção, campos) segue as cores dele.
    fn theme_window(&self, id: WindowId) -> Theme {
        let Some(p) = self.postits.iter().find(|p| WindowId(p.id) == id && id != WindowId::MAIN) else { return self.theme() };
        let (fundo, barra) = CORES_POSTIT[p.cor];
        let (fundo, barra, tinta) = (Color::hex(fundo).expect("cor"), Color::hex(barra).expect("cor"), Color::hex(TINTA_POSTIT).expect("cor"));
        Theme { background: if cfg!(windows) { fundo } else { Color::TRANSPARENT }, surface: fundo, text: tinta, muted: tinta.alpha(0.55), primary: tinta, border: barra, ..Theme::light() }
    }

    fn theme(&self) -> Theme {
        let c = self.cores();
        let base = if self.escuro { Theme::dark() } else { Theme::light() };
        Theme { background: if cfg!(windows) { c.papel } else { Color::TRANSPARENT }, surface: c.papel, text: c.texto, muted: c.numeros, primary: c.acento, border: c.borda, ..base }
    }

    fn view_window(&self, id: WindowId) -> Element<'_, Msg> {
        match self.postits.iter().find(|p| WindowId(p.id) == id) {
            Some(p) if id != WindowId::MAIN => self.postit(p),
            _ if id == WindowId::MAIN => self.view(),
            _ => Space::new(Length::FILL, Length::FILL).into(),
        }
    }

    fn on_window_event(&self, id: WindowId, ev: &Event) -> Option<Msg> {
        if id == WindowId::MAIN {
            return self.on_event(ev);
        }
        match ev {
            Event::CloseRequested => Some(Msg::PostItFechar(id.0)),
            #[cfg(windows)]
            Event::Resized(_) => Some(Msg::Recortar(id)),
            // O (0, 0) chega logo que a janela nasce, antes de o gerenciador pôr ela no lugar.
            Event::Moved(p) if *p != Point::ORIGIN => Some(Msg::PostItMoveu(id.0, *p)),
            Event::Key { key: Key::Character(k), modifiers, pressed: true, .. } if modifiers.control_key() && k.eq_ignore_ascii_case("n") => Some(Msg::NovoPostIt),
            _ => None,
        }
    }

    fn on_event(&self, ev: &Event) -> Option<Msg> {
        let Event::Key { key, modifiers, pressed: true, .. } = ev else {
            return match ev {
                Event::CloseRequested => Some(Msg::Fechar),
                Event::Resized(s) => Some(Msg::Tamanho(*s)),
                Event::FileDropped(p) => Some(Msg::Abertos(vec![p.clone()])),
                Event::Wheel { dy, modifiers, .. } if modifiers.control_key() => {
                    let soma = self.zoom.get() + dy;
                    self.zoom.set(if soma.abs() >= 40.0 { 0.0 } else { soma });
                    (soma.abs() >= 40.0).then(|| Msg::Fonte(soma.signum()))
                }
                _ => None,
            };
        };
        // Por cima de tudo: um atalho não pode mexer na nota de trás.
        if self.opiniao.is_some() {
            return (*key == Key::Named(NamedKey::Escape)).then_some(Msg::Esc);
        }
        match key {
            Key::Named(NamedKey::Enter) if modifiers.alt_key() => return Some(Msg::Propriedades),
            Key::Named(NamedKey::Escape) => return Some(Msg::Esc),
            Key::Named(NamedKey::F11) => return Some(Msg::TelaCheia),
            Key::Named(NamedKey::F3) => return Some(if self.busca.is_none() { Msg::Localizar(false) } else if modifiers.shift_key() { Msg::Anterior } else { Msg::Proximo }),
            Key::Named(NamedKey::F5) => return Some(Msg::DataHora),
            _ => {}
        }
        if !(modifiers.control_key() || modifiers.super_key()) {
            return None;
        }
        let shift = modifiers.shift_key();
        match key {
            Key::Named(NamedKey::Tab) => Some(Msg::ProximaAba),
            Key::Character(k) => match k.to_lowercase().as_str() {
                "n" if shift => Some(Msg::PostItDaSelecao),
                "t" if shift => Some(Msg::ReabrirFechada),
                "n" | "t" => Some(Msg::Nova),
                "o" => Some(Msg::Abrir),
                "q" => Some(Msg::Sair),
                "s" if shift => Some(Msg::SalvarComo),
                "b" => Some(Msg::Formatar(Formato::Negrito)),
                "i" => Some(Msg::Formatar(Formato::Italico)),
                "x" if shift => Some(Msg::Formatar(Formato::Tachado)),
                "e" => Some(Msg::Formatar(Formato::Codigo)),
                "k" => Some(Msg::Formatar(Formato::Link)),
                // Ctrl+Shift+7/8/9: no teclado ABNT o Shift muda a tecla para & * (, por isso os dois.
                "8" | "*" if shift => Some(Msg::Formatar(Formato::Lista)),
                "7" | "&" if shift => Some(Msg::Formatar(Formato::Numerada)),
                "9" | "(" if shift => Some(Msg::Formatar(Formato::Tarefa)),
                d @ ("1" | "2" | "3" | "4" | "5" | "6") => Some(Msg::Formatar(Formato::Titulo(d.parse().expect("dígito")))),
                "s" => Some(Msg::Salvar),
                "w" => Some(Msg::FecharAba(self.abas[self.ativa].id)),
                "f" => Some(Msg::Localizar(false)),
                "h" => Some(Msg::Localizar(true)),
                "g" | "l" => Some(Msg::IrPara),
                "=" | "+" => Some(Msg::Fonte(1.0)),
                "-" => Some(Msg::Fonte(-1.0)),
                "0" => Some(Msg::Fonte(0.0)),
                _ => None,
            },
            _ => None,
        }
    }

    fn view(&self) -> Element<'_, Msg> {
        let c = self.cores();
        let editor = text_editor(self.conteudo())
            .size(self.prefs.tamanho)
            .font(match self.prefs.fonte {
                Fonte::Mono => Font::MONO,
                Fonte::Sans => Font::DEFAULT,
                Fonte::Serif => Font::SERIF,
            })
            .wrap(self.prefs.quebra)
            .line_numbers(!self.compacta())
            .padding(Padding { top: 14.0, right: 16.0, bottom: 8.0, left: 22.0 })
            .on_change(Msg::Mudou)
            // Alt+↑/↓ move a linha; Ctrl+Shift+D ou Shift+Alt+↓ duplica (como no VS Code).
            .on_key(|k, m| match k {
                Key::Named(NamedKey::ArrowDown) if m.alt_key() && m.shift_key() => Some(Msg::DuplicarLinha),
                Key::Named(s @ (NamedKey::ArrowUp | NamedKey::ArrowDown)) if m.alt_key() && !m.control_key() => Some(Msg::MoverLinha(*s == NamedKey::ArrowDown)),
                Key::Character(d) if m.control_key() && m.shift_key() && d.eq_ignore_ascii_case("d") => Some(Msg::DuplicarLinha),
                _ => None,
            })
            .autofocus(self.foco)
            .invisibles(self.prefs.invisiveis)
            .warnings(avisos(self.suspeitas()))
            .on_link(Msg::AbrirLink)
            .markdown(self.abas[self.ativa].markdown)
            .style(move |_, _| Style::default().background(c.papel).text_color(c.texto));
        // JSON em três cores: chave, valor e os sinais.
        let valor = Color::hex(if self.escuro { "#7ec699" } else { "#1a7f37" }).expect("cor");
        let editor = if self.abas[self.ativa].json {
            editor.colors(move |linha| json::papeis(linha).into_iter().map(|(r, p)| (r, match p {
                json::Papel::Chave => c.acento,
                json::Papel::Valor => valor,
                json::Papel::Sinal => c.mudo,
            })).collect())
        } else {
            editor
        };
        let editor: Element<'_, Msg> = match self.hex_ativo() {
            Some(h) => text_editor(h)
                .size(self.prefs.tamanho)
                .font(Font::MONO)
                .wrap(false)
                .read_only(true)
                .padding(Padding { top: 14.0, right: 16.0, bottom: 8.0, left: 22.0 })
                .style(move |_, _| Style::default().background(c.papel).text_color(c.texto))
                .into(),
            None => editor.into(),
        };
        let topo = container(self.barra(c)).width(Length::FILL).style(move |_| Style::default().background(c.barra).backdrop_blur(20.0));
        let linha = || container(Space::new(Length::FILL, 1.0)).style(caixa(c.borda, Border::default()));
        let painel = if self.painel_postits { Some(self.lista_postits(c)) } else { self.propriedades.then(|| self.propriedades(c)) };
        // Janela estreita: o painel abre por cima do editor (ao lado, o editor virava uma tira).
        let (ao_lado, por_cima) = if self.compacta() { (None, painel) } else { (painel, None) };
        let meio = row![column![].push_maybe(self.formatos(c)).push_maybe(self.barra_json(c)).push(editor).width(Length::FILL).height(Length::FILL)].push_maybe(ao_lado).height(Length::FILL);
        let corpo = column![topo, meio, linha(), self.rodape(c)];
        let mut camadas = stack![corpo];
        if let Some(p) = por_cima {
            camadas = camadas.push(container(p).width(Length::FILL).height(Length::FILL).align_x(Align::End).padding(Padding { top: ALTURA_BARRA, bottom: 31.0, ..Padding::ZERO }));
        }
        camadas = camadas.push(self.alcas());
        if let Some(b) = self.ir_para(c).or_else(|| self.busca(c)) {
            camadas = camadas.push(b);
        }
        if self.menu {
            camadas = camadas.push(self.menu(c));
        }
        if self.menu_selecao {
            camadas = camadas.push(self.menu_selecao(c));
        }
        if let Some(reabrir) = self.menu_cod {
            camadas = camadas.push(self.menu_codificacao(c, reabrir));
        }
        if let Some(id) = self.confirmar {
            camadas = camadas.push(self.confirmacao(c, id));
        }
        if let Some(o) = &self.opiniao {
            camadas = camadas.push(o.view(c, Size::new(self.largura, self.altura), self.foco));
        }
        if !self.prefs.configurado {
            camadas = camadas.push(self.boas_vindas(c));
        }
        container(camadas).width(Length::FILL).height(Length::FILL).clip(true).style(move |_| Style::default().background(c.papel).border(Border::rounded(RAIO_JANELA).color(c.borda, 1.0)).text_color(c.texto)).into()
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn palavra_inteira() {
        assert_eq!(achar_palavra("width id hidden", "id", 0, false), Some((6, 8)));
        assert_eq!(achar_palavra("width_id", "id", 0, false), None);
        assert_eq!(achar_palavra("Café café", "CAFÉ", 1, false), Some((6, 11)));
        assert_eq!(achar_palavra("Café", "café", 0, true), None);
        assert_eq!(trocar_palavras("id, idade, (id)", "id", "x", false), ("x, idade, (x)".into(), 2));
    }

    /// F3 e Shift+F3 vão e voltam pelas ocorrências, também só as inteiras.
    #[test]
    fn localizar_vai_e_volta() {
        let mut n = Notas::novo();
        for (palavra, volta) in [(false, vec![3, 2, 1, 4]), (true, vec![3, 1, 4, 3])] {
            n.abas[n.ativa].conteudo = Some(Content::with_text("id\nwidth\nid\nid"));
            // O editor só existe depois do primeiro quadro.
            capture(&n.view(), TAMANHO_JANELA, 1.0, &n.theme(), &mut Renderer::new(), None);
            n.conteudo().set_cursor(4, 1);
            n.busca = Some(Busca { termo: "id".into(), palavra, ..Default::default() });
            let linhas: Vec<usize> = (0..4).map(|_| { let _ = n.update(Msg::Anterior); n.conteudo().cursor().0 }).collect();
            assert_eq!(linhas, volta, "palavra inteira: {palavra}");
            assert_eq!(n.conteudo().selection().as_deref(), Some("id"));
        }
        n.conteudo().set_cursor(1, 1);
        let _ = n.update(Msg::Proximo);
        let _ = n.update(Msg::Proximo);
        assert_eq!(n.conteudo().cursor().0, 3);
        let _ = n.update(Msg::Anterior);
        assert_eq!(n.conteudo().cursor().0, 1);
    }

    /// O log que cresce mantém a lista de palavras suspeitas certa: a de antes fica, a nova entra.
    #[test]
    fn log_ao_vivo_guarda_as_suspeitas() {
        let pasta = std::env::temp_dir().join(format!("feathernotes-vivo-{}", std::process::id()));
        std::fs::create_dir_all(&pasta).unwrap();
        let arq = pasta.join("a.log");
        std::fs::write(&arq, "https://pаypal.com\nfim").unwrap();
        let mut n = Notas::novo();
        let _ = n.update(Msg::Abertos(vec![arq.clone()]));
        capture(&n.view(), TAMANHO_JANELA, 1.0, &n.theme(), &mut Renderer::new(), None);
        let mut ver = |mais: &str| {
            std::thread::sleep(Duration::from_millis(20));
            std::io::Write::write_all(&mut std::fs::OpenOptions::new().append(true).open(&arq).unwrap(), mais.as_bytes()).unwrap();
            let _ = n.suspeitas();
            let _ = n.update(Msg::Disco);
            assert!(n.conteudo().text().ends_with(mais));
            // Guardada para a versão nova: não vai varrer de novo.
            let guardada = n.suspeitas.borrow().as_ref().is_some_and(|(k, _)| *k == n.chave());
            (guardada, Notas::palavras_suspeitas(&n.suspeitas()))
        };
        assert_eq!(ver(" da linha\nok\n"), (true, vec!["pаypal".to_string()]));
        assert_eq!(ver("gοogle.com\nа"), (false, vec!["pаypal".to_string(), "gοogle".into()]));
        // A última linha tinha um "а" cirílico sozinho: colado ao resto, vira suspeito.
        assert_eq!(ver("pple"), (false, vec!["pаypal".to_string(), "gοogle".into(), "аpple".into()]));
        let _ = std::fs::remove_dir_all(&pasta);
    }

    /// Na décima abertura a janela da opinião aparece, desenha (também na janela mínima) e o Esc fecha.
    #[test]
    fn opiniao_aparece_uma_vez() {
        let mut n = Notas::novo();
        n.prefs.configurado = true;
        let vezes: Vec<usize> = (1..30).filter(|_| { n.contar_abertura(); n.opiniao.take().is_some() }).collect();
        assert_eq!(vezes, vec![10]);
        assert_eq!(arquivo::ler_preferencias().aberturas, 29);
        let _ = n.update(Msg::Opiniao(opiniao::Msg::Abrir));
        let _ = n.update(Msg::Opiniao(opiniao::Msg::Nota(2)));
        let _ = n.update(Msg::Opiniao(opiniao::Msg::Copiar));
        assert!(n.opiniao.as_ref().unwrap().recado.as_ref().unwrap().contains("copiado"));
        for (nome, tam, escuro) in [("grande", TAMANHO_JANELA, false), ("escuro", TAMANHO_JANELA, true), ("minima", Size::new(420.0, 260.0), false)] {
            (n.largura, n.altura, n.escuro) = (tam.width, tam.height, escuro);
            let png = capture(&n.view(), tam, 1.0, &n.theme(), &mut Renderer::new(), None);
            assert!(png.len() > 5_000);
            if let Some(d) = std::env::var_os("FEATHERNOTES_CAPTURAR") {
                std::fs::write(PathBuf::from(&d).join(format!("opiniao-{nome}.png")), png).unwrap();
            }
        }
        // O que se digita vai para a janela, não para a nota atrás dela.
        let nota = n.conteudo().text();
        let (mut r, mut estados, mut msgs) = (Renderer::new(), States::default(), Vec::new());
        for letra in ["o", "i"] {
            let tela = n.view();
            r.begin(TAMANHO_JANELA, 1.0, Color::TRANSPARENT);
            let no = layout(&tela, TAMANHO_JANELA, &mut r, &estados, &n.theme());
            draw(&tela, &no, &mut r, &estados, &n.theme(), None, false);
            let ev = Event::Key { key: Key::Character(letra.into()), text: Some(letra.into()), modifiers: Modifiers::empty(), pressed: true };
            dispatch(&tela, &no, &ev, &mut EventCx { renderer: &mut r, states: &mut estados, cursor: None, messages: &mut msgs, window: &mut Vec::new(), redraw: false, clipboard: &mut MemoryClipboard::default() });
        }
        assert_eq!(n.conteudo().text(), nota);
        let opiniao::Acao::Copiar(t) = n.opiniao.as_mut().unwrap().atualizar(opiniao::Msg::Copiar) else { panic!() };
        assert!(t.starts_with("[FeatherNotes] Uso: Bom\n\noi\n"), "{t}");
        let _ = n.update(Msg::Esc);
        assert!(n.opiniao.is_none());
    }

    /// Com a opinião aberta, os atalhos não mexem na nota de trás (Ctrl+B punha ** nela, Ctrl+W fechava a aba).
    #[test]
    fn atalhos_nao_passam_da_opiniao() {
        let mut n = Notas::novo();
        let tecla = |n: &Notas, key, modifiers| n.on_event(&Event::Key { key, text: None, modifiers, pressed: true });
        assert!(tecla(&n, Key::Character("b".into()), Modifiers::CONTROL).is_some());
        let _ = n.update(Msg::Opiniao(opiniao::Msg::Abrir));
        for letra in ["b", "w", "k", "s"] {
            assert!(tecla(&n, Key::Character(letra.into()), Modifiers::CONTROL).is_none(), "Ctrl+{letra}");
        }
        assert!(tecla(&n, Key::Named(NamedKey::F5), Modifiers::empty()).is_none());
        assert!(matches!(tecla(&n, Key::Named(NamedKey::Escape), Modifiers::empty()), Some(Msg::Esc)));
    }

    /// O arquivo mudou mas não dá para reler (passou do limite): o cursor fica onde a pessoa lia.
    #[test]
    fn disco_ilegivel_nao_move_o_cursor() {
        let pasta = std::env::temp_dir().join(format!("feathernotes-cursor-{}", std::process::id()));
        std::fs::create_dir_all(&pasta).unwrap();
        let arq = pasta.join("a.log");
        std::fs::write(&arq, "um\ndois\ntrês\nquatro\n").unwrap();
        let mut n = Notas::novo();
        let _ = n.update(Msg::Abertos(vec![arq.clone()]));
        capture(&n.view(), TAMANHO_JANELA, 1.0, &n.theme(), &mut Renderer::new(), None);
        n.conteudo().set_cursor(2, 3);
        std::thread::sleep(Duration::from_millis(20));
        std::fs::OpenOptions::new().write(true).open(&arq).unwrap().set_len(MAIOR_ARQUIVO + 100).unwrap();
        let _ = n.update(Msg::Disco);
        assert!(n.abas[n.ativa].mudou_fora);
        assert_eq!(n.conteudo().cursor(), (2, 3));
        let _ = std::fs::remove_dir_all(&pasta);
    }

    /// O log comum termina em quebra: o pedaço novo entra sem reler o arquivo, e o texto da aba segue
    /// igual ao do disco (também com linhas vazias no fim e linha pela metade, que relê).
    #[test]
    fn log_que_termina_em_quebra_nao_e_relido() {
        let pasta = std::env::temp_dir().join(format!("feathernotes-quebra-{}", std::process::id()));
        std::fs::create_dir_all(&pasta).unwrap();
        for quebra in ["\n", "\r\n"] {
            for (inicio, pedacos, relidos) in [
                ("um\ndois\n", ["novo\n", "a\nb\n", "\n", "fim\n"], 0),
                ("um\n\n\n", ["novo\n", "\n\n", "a\n", "b\n"], 0),
                ("um\ndois\n", ["met", "ade\n", "c\n", "d\n"], 1),
            ] {
                let com = |t: &str| t.replace('\n', quebra);
                let arq = pasta.join("a.log");
                std::fs::write(&arq, com(inicio)).unwrap();
                let mut n = Notas::novo();
                let _ = n.update(Msg::Abertos(vec![arq.clone()]));
                let mut zeros = 0;
                for pedaco in pedacos {
                    capture(&n.view(), TAMANHO_JANELA, 1.0, &n.theme(), &mut Renderer::new(), None);
                    std::thread::sleep(Duration::from_millis(20));
                    std::io::Write::write_all(&mut std::fs::OpenOptions::new().append(true).open(&arq).unwrap(), com(pedaco).as_bytes()).unwrap();
                    let _ = n.update(Msg::Disco);
                    assert_eq!(n.conteudo().text(), std::fs::read_to_string(&arq).unwrap());
                    assert!(!n.abas[n.ativa].alterada());
                    // Relido, o texto volta à versão 0.
                    zeros += usize::from(n.conteudo().version() == 0);
                }
                // No CRLF a quebra que completa a linha pela metade também relê.
                let relidos = if quebra == "\r\n" { relidos * 2 } else { relidos };
                assert_eq!(zeros, relidos, "{inicio:?} {pedacos:?}");
            }
        }
        let _ = std::fs::remove_dir_all(&pasta);
    }

    #[test]
    fn log_crescendo() {
        let pasta = std::env::temp_dir().join(format!("feathernotes-log-{}", std::process::id()));
        std::fs::create_dir_all(&pasta).unwrap();
        let arq = pasta.join("a.log");
        std::fs::write(&arq, "um\ndois").unwrap();
        // Só cresceu: vem o pedaço novo; a letra cortada no meio (é = 2 bytes) fica para depois.
        std::fs::write(&arq, b"um\ndois\ntr\xc3").unwrap();
        assert_eq!(acrescimo(&arq, 7, Cod::Utf8, "dois"), Some(("\ntr".into(), false)));
        // Reescrito com outro começo: relê tudo.
        std::fs::write(&arq, "xx\nzzzz\ntrês").unwrap();
        assert_eq!(acrescimo(&arq, 7, Cod::Utf8, "dois"), None);
        // A quebra escondida na última linha da aba; com a linha nova pela metade, relê.
        std::fs::write(&arq, "um\r\ndois\r\ntrês\r\n").unwrap();
        assert_eq!(acrescimo(&arq, 10, Cod::Utf8, "dois"), Some(("três\r\n".into(), true)));
        std::fs::write(&arq, "um\ndois\ntrê").unwrap();
        assert_eq!(acrescimo(&arq, 8, Cod::Utf8, "dois"), None);
        // Encolheu, ou outra codificação: relê tudo.
        assert_eq!(acrescimo(&arq, 100, Cod::Utf8, "dois"), None);
        let _ = std::fs::remove_dir_all(&pasta);
    }

    #[test]
    fn prefixos_trocam_e_desligam() {
        let c = Content::with_text("item");
        capture(&text_editor::<Msg>(&c).into(), Size::new(300.0, 100.0), 1.0, &Theme::light(), &mut Renderer::new(), None);
        formatar(&c, Formato::Lista);
        assert_eq!(c.text(), "- item");
        formatar(&c, Formato::Tarefa);
        assert_eq!(c.text(), "- [ ] item");
        formatar(&c, Formato::Titulo(2));
        assert_eq!(c.text(), "## item");
        formatar(&c, Formato::Titulo(2));
        assert_eq!(c.text(), "item");
        formatar(&c, Formato::Numerada);
        assert_eq!(c.text(), "1. item");
        // Com recuo, o riscado entra depois do "##" mesmo pegando a linha toda.
        let c = Content::with_text(" ## oi");
        capture(&text_editor::<Msg>(&c).into(), Size::new(300.0, 100.0), 1.0, &Theme::light(), &mut Renderer::new(), None);
        c.find_next(" ## oi", true);
        formatar(&c, Formato::Tachado);
        assert_eq!(c.text(), " ## ~~oi~~");
    }

    #[test]
    fn codigo_vira_bloco_de_tres_crases() {
        let montar = |t: &str| {
            let c = Content::with_text(t);
            capture(&text_editor::<Msg>(&c).into(), Size::new(300.0, 100.0), 1.0, &Theme::light(), &mut Renderer::new(), None);
            c
        };
        // Sem seleção, numa linha vazia: o bloco, com o cursor dentro.
        let c = montar("");
        formatar(&c, Formato::Codigo);
        assert_eq!((c.text().as_str(), c.cursor()), ("```\n\n```\n", (2, 1)));
        // Numa linha com texto, o bloco vai para a linha de baixo.
        let c = montar("oi");
        c.go_to_line(1);
        c.find_next("oi", true);
        formatar(&c, Formato::Codigo);
        assert_eq!(c.text(), "`oi`");
        let c = montar("oi");
        c.find_next("oi", true);
        c.insert("oi");
        formatar(&c, Formato::Codigo);
        assert_eq!((c.text().as_str(), c.cursor().0), ("oi\n```\n\n```\n", 3));
    }

    #[test]
    fn tabela_do_html() {
        let html = "antes\n<TABLE><thead><tr><th>Nome</th><th>Preço</th></tr></thead><tr><td><b>Café</b> &amp; pão</td><td>R$ 5|6</td></tr><tr><td>Só</td></tr></table>\ndepois";
        assert_eq!(tabela_html(html), "antes\n| Nome | Preço |\n| --- | --- |\n| Café & pão | R$ 5\\|6 |\n| Só |  |\n\ndepois");
        assert_eq!(celula("Ca<b>fé</b> R$<span>5</span>"), "Café R$5");
        assert_eq!(celula("um<br>dois<p>três</p>"), "um dois três");
    }

    /// O texto selecionado que não é HTML fica, e a tabela vem depois dele.
    #[test]
    fn tabela_nao_apaga_a_selecao() {
        let c = Content::with_text("Nome Idade");
        capture(&text_editor::<Msg>(&c).into(), Size::new(300.0, 100.0), 1.0, &Theme::light(), &mut Renderer::new(), None);
        c.find_next("Nome Idade", true);
        formatar(&c, Formato::Tabela);
        assert_eq!(c.text(), "Nome Idade\n\n| Coluna 1 | Coluna 2 |\n| --- | --- |\n|  |  |\n");
    }

    /// Excluir manda para a lixeira (o texto fica); só "Apagar" da lixeira tira de vez; vazio some ao fechar.
    #[test]
    fn postit_excluido_vai_para_a_lixeira() {
        let mut n = Notas::novo();
        let _ = n.update(Msg::NovoPostIt);
        let id = n.postits.last().unwrap().id;
        let p = n.postits.last_mut().unwrap();
        // Como se tivesse digitado: a versão gravada fica para trás.
        p.conteudo = Content::with_text("lembrar");
        p.gravado = u64::MAX;
        let _ = n.update(Msg::PostItFechar(id));
        assert!(n.postits.iter().any(|p| p.id == id && p.confirmar), "com texto pergunta antes");
        let _ = n.update(Msg::PostItResposta(id, Some(true)));
        let p = n.postits.iter().find(|p| p.id == id).expect("continua na lista");
        assert!(p.excluido && !p.aberto);
        assert_eq!(std::fs::read_to_string(arquivo::texto_postit(id)).unwrap(), "lembrar");
        // Apagar só vale na lixeira: restaurado, o pedido não apaga.
        let _ = n.update(Msg::RestaurarPostIt(id));
        let _ = n.update(Msg::ApagarPostIt(id));
        assert!(n.postits.iter().any(|p| p.id == id && !p.excluido));
        let _ = n.update(Msg::PostItResposta(id, Some(true)));
        let _ = n.update(Msg::ApagarPostIt(id));
        assert!(!n.postits.iter().any(|p| p.id == id));
        assert!(!arquivo::texto_postit(id).exists());
        // Vazio fecha sem perguntar e não fica na lista.
        let _ = n.update(Msg::NovoPostIt);
        let vazio = n.postits.last().unwrap().id;
        let _ = n.update(Msg::PostItFechar(vazio));
        assert!(!n.postits.iter().any(|p| p.id == vazio));
    }

    /// Salvar recusa o que não cabe sem tocar no arquivo, aplica a quebra escolhida e mantém as
    /// permissões; arquivo que não abre não fica "alterado" (não iria por cima do original).
    #[test]
    fn salvar_e_carregar_arquivos() {
        let pasta = std::env::temp_dir().join(format!("feathernotes-salvar-{}", std::process::id()));
        std::fs::create_dir_all(&pasta).unwrap();
        let arq = pasta.join("a.sh");
        std::fs::write(&arq, "a\nb").unwrap();
        #[cfg(unix)]
        std::fs::set_permissions(&arq, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        let mut n = Notas::novo();
        let _ = n.update(Msg::Abertos(vec![arq.clone()]));
        let id = n.abas[n.ativa].id;
        assert_eq!(n.conteudo().text(), "a\nb");
        n.abas[n.ativa].conteudo = Some(Content::with_text("a\n€"));
        n.abas[n.ativa].cod = Cod::Latin1;
        assert!(!n.salvar(id, arq.clone()), "€ não cabe em Latin-1");
        assert_eq!(std::fs::read(&arq).unwrap(), b"a\nb");
        n.abas[n.ativa].cod = Cod::Utf8;
        let _ = n.update(Msg::QuebraLinha(Quebra::Crlf));
        // Escolheu e o app caiu sem salvar: a próxima vez volta com CRLF e a aba ainda alterada.
        let mut volta = Notas::novo();
        let i = volta.abas.iter().position(|a| a.id == id).unwrap();
        volta.carregar(i);
        assert_eq!((volta.abas[i].quebra, volta.abas[i].converter, volta.abas[i].alterada()), (Quebra::Crlf, true, true));
        assert!(n.salvar(id, arq.clone()));
        assert_eq!(std::fs::read(&arq).unwrap(), "a\r\n€".as_bytes());
        assert!(!n.abas[n.ativa].alterada());
        #[cfg(unix)]
        assert_eq!(std::os::unix::fs::PermissionsExt::mode(&std::fs::metadata(&arq).unwrap().permissions()) & 0o777, 0o755);
        // Outro programa reescreve o arquivo (a data muda): a aba sem alterações recarrega sozinha.
        let mudar_fora = |t: &str, segundos: u64| {
            std::fs::write(&arq, t).unwrap();
            let f = std::fs::File::options().write(true).open(&arq).unwrap();
            f.set_modified(std::time::SystemTime::now() + Duration::from_secs(segundos)).unwrap();
        };
        mudar_fora("de fora", 10);
        n.conferir_disco();
        assert_eq!(n.conteudo().text(), "de fora");
        // Log crescendo: entra só o fim, sem aviso e sem a aba ficar alterada.
        mudar_fora("de fora\nmais", 15);
        n.conferir_disco();
        assert_eq!(n.conteudo().text(), "de fora\nmais");
        assert!(!n.abas[n.ativa].alterada() && n.abas[n.ativa].tamanho == 12);
        // Com alterações aqui: só marca; o primeiro Salvar avisa, o segundo grava por cima.
        n.conteudo().insert("meu ");
        mudar_fora("de fora 2", 20);
        n.conferir_disco();
        let meu = n.conteudo().text();
        assert!(n.abas[n.ativa].mudou_fora && meu.contains("meu"), "{meu}");
        let id = n.abas[n.ativa].id;
        assert!(!n.salvar(id, arq.clone()), "avisa antes de gravar por cima");
        assert_eq!(std::fs::read_to_string(&arq).unwrap(), "de fora 2");
        assert!(n.salvar(id, arq.clone()));
        assert_eq!(std::fs::read_to_string(&arq).unwrap(), meu);
        assert!(!n.abas[n.ativa].mudou_fora);
        let _ = n.update(Msg::Abertos(vec![pasta.join("nao-existe.txt")]));
        assert!(!n.abas[n.ativa].alterada() && n.conteudo().text().is_empty());
        // Grande demais (arquivo esparso, não ocupa o disco): não lê, e a aba vazia fica sem o caminho.
        let grande = pasta.join("grande.log");
        std::fs::File::create(&grande).unwrap().set_len(MAIOR_ARQUIVO + 1).unwrap();
        let _ = n.update(Msg::Abertos(vec![grande]));
        assert!(n.abas[n.ativa].caminho.is_none() && !n.abas[n.ativa].alterada(), "não salva o vazio por cima");
        assert!(n.aviso.as_deref().is_some_and(|a| a.contains("limite")), "{:?}", n.aviso);
        let _ = std::fs::remove_dir_all(&pasta);
    }

    /// A seleção é trocada por ela transformada (um Ctrl+Z volta); o que não decodifica só avisa.
    #[test]
    fn transforma_a_selecao() {
        let mut n = Notas::novo();
        n.prefs.configurado = true;
        n.abas[n.ativa].conteudo = Some(Content::with_text("senha: c2VncmVkbw== fim"));
        let tela = |n: &Notas| capture(&n.view(), Size::new(980.0, 420.0), 1.0, &n.theme(), &mut Renderer::new(), None);
        tela(&n);
        n.conteudo().find_next("c2VncmVkbw==", true);
        let _ = n.update(Msg::MenuSelecao);
        let png = tela(&n);
        assert!(png.len() > 10_000, "o menu desenha");
        assert_eq!(n.contagem_selecao.borrow().as_ref().map(|c| c.1), Some((1, 12)), "a contagem do rodapé fica guardada");
        if let Some(d) = std::env::var_os("FEATHERNOTES_CAPTURAR") {
            std::fs::write(PathBuf::from(&d).join("selecao.png"), png).unwrap();
        }
        let _ = n.update(Msg::Transformar(transformar::Jeito::Base64, true));
        assert_eq!((n.conteudo().text().as_str(), n.menu_selecao), ("senha: segredo fim", false));
        n.conteudo().undo();
        assert_eq!(n.conteudo().text(), "senha: c2VncmVkbw== fim");
        n.conteudo().find_next("senha", true);
        let _ = n.update(Msg::Transformar(transformar::Jeito::Base64, true));
        assert_eq!(n.conteudo().text(), "senha: c2VncmVkbw== fim");
        assert!(n.aviso.as_deref().is_some_and(|a| a.starts_with("Não decodificou")), "{:?}", n.aviso);
        let _ = n.update(Msg::Transformar(transformar::Jeito::Maiusculas, false));
        assert_eq!(n.conteudo().text(), "SENHA: c2VncmVkbw== fim");
    }

    /// Link que não é da web nem e-mail não abre: só avisa.
    #[test]
    fn link_de_arquivo_nao_abre() {
        let mut n = Notas::novo();
        let _ = n.update(Msg::AbrirLink("file:///etc/passwd".into()));
        assert_eq!(n.aviso.as_deref(), Some("Não abre este tipo de link: file:///etc/passwd"));
    }

    /// A contagem numa passada só bate com a das três passadas de antes.
    #[test]
    fn contar_bate_com_o_jeito_antigo() {
        for t in ["", "  ", "a", " olá  mundo\r\n\tcom\u{a0}nbsp\n", "x\ny z\n\n"] {
            assert_eq!(contar(t), [t.split_whitespace().count(), t.chars().filter(|c| !c.is_whitespace()).count(), t.chars().filter(|&c| c != '\n' && c != '\r').count()], "{t:?}");
        }
    }

    /// Texto grande: digitando, a procura de letras disfarçadas espera a pausa de 2 s.
    #[test]
    fn suspeitas_em_texto_grande_esperam_a_pausa() {
        let mut n = Notas::novo();
        n.abas[n.ativa].conteudo = Some(Content::with_text(&"linha\n".repeat(100_001)));
        assert!(n.suspeitas().is_empty());
        n.conteudo().insert("pаypal ");
        let _ = n.mudou();
        assert!(n.suspeitas().is_empty(), "enquanto digita, fica a lista anterior");
        let _ = n.update(Msg::Copiar);
        assert_eq!(Notas::palavras_suspeitas(&n.suspeitas()), vec!["pаypal"]);
    }

    /// O rodapé conta as palavras de link falso, e o clique passa de uma para a outra.
    #[test]
    fn palavras_suspeitas_no_rodape() {
        let mut n = Notas::novo();
        n.prefs.configurado = true;
        n.abas[n.ativa].conteudo = Some(Content::with_text("Sua conta foi bloqueada.\nEntre em https://pаypal.com/login para liberar.\nOu ligue para o suporte da gοogle.com.\nNovo endereço: аррӏе.com\nПривет, olá, café, Δt = 2πr: normal.\n"));
        let tela = |n: &Notas| capture(&n.view(), Size::new(980.0, 420.0), 1.0, &n.theme(), &mut Renderer::new(), None);
        tela(&n);
        assert_eq!(Notas::palavras_suspeitas(&n.suspeitas()), vec!["pаypal", "gοogle", "аррӏе"]);
        let _ = n.update(Msg::ProximaSuspeita);
        assert_eq!(n.conteudo().selection().as_deref(), Some("pаypal"));
        let _ = n.update(Msg::ProximaSuspeita);
        assert_eq!(n.conteudo().selection().as_deref(), Some("gοogle"));
        let _ = n.update(Msg::ProximaSuspeita);
        assert_eq!(n.conteudo().selection().as_deref(), Some("аррӏе"));
        let _ = n.update(Msg::ProximaSuspeita);
        assert_eq!(n.conteudo().selection().as_deref(), Some("pаypal"));
        let png = tela(&n);
        if let Some(d) = std::env::var_os("FEATHERNOTES_CAPTURAR") {
            std::fs::write(PathBuf::from(&d).join("alfabetos.png"), png).unwrap();
            // Com o mouse sobre o "pаypal" (posição do texto fixo acima): a dica aberta.
            let (e, tam, st) = (n.view(), Size::new(980.0, 420.0), States::default());
            let mut r = Renderer::new();
            r.begin(tam, 1.0, Color::TRANSPARENT);
            let no = layout(&e, tam, &mut r, &st, &n.theme());
            draw(&e, &no, &mut r, &st, &n.theme(), Some(Point::new(243.0, 92.0)), false);
            std::fs::write(PathBuf::from(&d).join("alfabetos-dica.png"), r.pixmap.encode_png().unwrap()).unwrap();
        }
    }

    /// A tela desenha sem GPU nos dois temas, com o menu, a busca e a confirmação abertos.
    #[test]
    fn tela_desenha() {
        for escuro in [false, true] {
            let mut n = Notas::novo();
            n.escuro = escuro;
            n.menu = true;
            n.busca = Some(Busca { termo: "a".into(), troca: String::new(), maiusculas: true, ..Default::default() });
            n.prefs.invisiveis = true;
            // Texto fixo: o teste não depende da sessão de quem roda.
            n.abas[n.ativa].markdown = true;
            n.abas[n.ativa].conteudo = Some(Content::with_text("Olá mundo\tcom tab\nZWSP aqui:\u{200b}x e NBSP:\u{a0}y\n# Título\n## Subtítulo\n**negrito**, *itálico*, ~~tachado~~ e `código`\n- [ ] tarefa\n- [x] feita\n1. item\n> citação\n[link](https://x.y)\n| a | b |\n|---|---|\n\n```text\nfeatherslide-gui\n    |-> feather-ui -> iced\n```\n"));
            n.confirmar = Some(n.abas[0].id);
            n.propriedades = true;
            let png = capture(&n.view(), Size::new(980.0, 680.0), 1.0, &n.theme(), &mut Renderer::new(), None);
            assert!(png.len() > 10_000);
            // A configuração inicial, por cima de tudo na primeira vez.
            if let Some(d) = std::env::var_os("FEATHERNOTES_CAPTURAR") {
                let (antes, conf) = (n.prefs.configurado, n.confirmar.take());
                n.prefs.configurado = false;
                std::fs::write(PathBuf::from(&d).join(format!("inicio-{escuro}.png")), capture(&n.view(), Size::new(980.0, 680.0), 1.0, &n.theme(), &mut Renderer::new(), None)).unwrap();
                (n.prefs.configurado, n.confirmar) = (antes, conf);
            }
            // O post-it desenha na janela dele.
            n.postits.push(PostIt { id: 77, conteudo: Content::with_text("Comprar pão\n- [ ] leite\n- [x] **café**"), cor: 0, aberto: true, fixo: true, posicao: None, excluido: false, confirmar: true, gravado: 0 });
            let nota = capture(&n.view_window(WindowId(77)), Size::new(280.0, 280.0), 1.0, &n.theme(), &mut Renderer::new(), None);
            assert!(nota.len() > 2_000);
            if let Some(d) = std::env::var_os("FEATHERNOTES_CAPTURAR") {
                std::fs::write(PathBuf::from(&d).join(format!("postit-{escuro}.png")), &nota).unwrap();
                // A lista, com um na lixeira.
                n.postits.push(PostIt { id: 78, conteudo: Content::with_text("## Reunião às 15h"), cor: 2, aberto: false, fixo: false, posicao: None, excluido: true, confirmar: false, gravado: 0 });
                let (menu, conf, prop) = (std::mem::take(&mut n.menu), n.confirmar.take(), std::mem::take(&mut n.propriedades));
                n.painel_postits = true;
                std::fs::write(PathBuf::from(&d).join(format!("lista-{escuro}.png")), capture(&n.view(), Size::new(980.0, 680.0), 1.0, &n.theme(), &mut Renderer::new(), None)).unwrap();
                (n.menu, n.confirmar, n.propriedades, n.painel_postits) = (menu, conf, prop, false);
                n.postits.pop();
            }
            if let Some(d) = std::env::var_os("FEATHERNOTES_CAPTURAR") {
                std::fs::write(PathBuf::from(&d).join(format!("tela-{escuro}.png")), &png).unwrap();
                n.confirmar = None;
                n.propriedades = false;
                std::fs::write(PathBuf::from(&d).join(format!("menu-{escuro}.png")), capture(&n.view(), Size::new(980.0, 680.0), 1.0, &n.theme(), &mut Renderer::new(), None)).unwrap();
                n.menu = false;
                n.busca = None;
                n.ir_para = Some("12".into());
                n.menu_cod = Some(false);
                n.propriedades = true;
                std::fs::write(PathBuf::from(&d).join(format!("limpa-{escuro}.png")), capture(&n.view(), Size::new(980.0, 680.0), 1.0, &n.theme(), &mut Renderer::new(), None)).unwrap();
            }
            // A barra do JSON, com um erro e depois formatado.
            n.update(Msg::Json(true));
            n.abas[n.ativa].conteudo = Some(Content::with_text("{\"b\": [1, 2], \"a\": {\"c\": true},}"));
            let erro = capture(&n.view(), Size::new(980.0, 680.0), 1.0, &n.theme(), &mut Renderer::new(), None);
            let _ = n.update(Msg::ArrumarJson(false, true));
            assert!(n.abas[n.ativa].conteudo.as_ref().unwrap().text().starts_with('{'));
            n.abas[n.ativa].conteudo = Some(Content::with_text("{\"b\": [1, 2], \"a\": {\"c\": true}}"));
            let _ = n.update(Msg::ArrumarJson(false, true));
            assert_eq!(n.abas[n.ativa].conteudo.as_ref().unwrap().text(), "{\n  \"a\": {\n    \"c\": true\n  },\n  \"b\": [\n    1,\n    2\n  ]\n}\n");
            assert!(n.abas[n.ativa].alterada());
            assert!(n.barra_json(n.cores()).is_some() && n.erro_json.borrow().as_ref().is_some_and(|(_, e)| e.is_none()));
            if let Some(d) = std::env::var_os("FEATHERNOTES_CAPTURAR") {
                std::fs::write(PathBuf::from(&d).join(format!("json-erro-{escuro}.png")), erro).unwrap();
                std::fs::write(PathBuf::from(&d).join(format!("json-{escuro}.png")), capture(&n.view(), Size::new(980.0, 680.0), 1.0, &n.theme(), &mut Renderer::new(), None)).unwrap();
            }
        }
    }

    /// Na janela mínima nada sai pelos lados (o que passa da altura rola). `FEATHERNOTES_CAPTURAR=<pasta>` grava as telas.
    #[test]
    fn telas_na_janela_minima() {
        let tam = Size::new(420.0, 260.0);
        let telas: [(&str, fn(&mut Notas)); 13] = [
            ("nada", |_| {}),
            ("menu", |n| n.menu = true),
            ("busca", |n| n.busca = Some(Busca { termo: "a".into(), trocar: true, ..Default::default() })),
            ("irpara", |n| n.ir_para = Some("12".into())),
            ("confirmar", |n| n.confirmar = Some(n.abas[0].id)),
            ("propriedades", |n| n.propriedades = true),
            ("postits", |n| { n.painel_postits = true; n.postits.push(PostIt { id: 77, conteudo: Content::with_text("Comprar pão"), cor: 0, aberto: true, fixo: true, posicao: None, excluido: false, confirmar: true, gravado: 0 }) }),
            ("codificacao", |n| n.menu_cod = Some(false)),
            ("outras", |n| { n.menu_cod = Some(true); n.outras_cod = true }),
            ("selecao", |n| { n.conteudo().set_cursor(0, 3); n.menu_selecao = true }),
            ("inicio", |n| n.prefs.configurado = false),
            ("json", |n| { let _ = n.update(Msg::Json(true)); n.abas[n.ativa].conteudo = Some(Content::with_text("{\"b\": [1, 2],}")) }),
            ("markdown", |n| { (n.abas[n.ativa].markdown, n.abas[n.ativa].json) = (true, false); n.aviso = Some("Não encontrado: um termo comprido de propósito".into()) }),
        ];
        for (nome, abrir) in telas {
            let mut n = Notas::novo();
            n.prefs.configurado = true;
            (n.largura, n.altura, n.escuro) = (tam.width, tam.height, false);
            n.abas[n.ativa].conteudo = Some(Content::with_text("Olá mundo\nsegunda linha\n"));
            abrir(&mut n);
            let (tela, tema, estados, mut r) = (n.view(), n.theme(), States::default(), Renderer::new());
            r.begin(tam, 1.0, Color::TRANSPARENT);
            let no = layout(&tela, tam, &mut r, &estados, &tema);
            for (_, no) in &pelicano::access_tree(&tela, &no, &mut r, &estados, &tema, "").nodes {
                let (Some(rotulo), Some(b)) = (no.label(), no.bounds()) else { continue };
                assert!(b.x0 > -1.0 && b.x1 < f64::from(tam.width) + 1.0, "{nome}: {rotulo:?} em {b:?}");
            }
            if let Some(d) = std::env::var_os("FEATHERNOTES_CAPTURAR") {
                std::fs::write(PathBuf::from(&d).join(format!("minima-{nome}.png")), capture(&tela, tam, 1.0, &tema, &mut Renderer::new(), None)).unwrap();
            }
        }
    }

    /// Prints da loja: `FEATHERNOTES_LOJA=<pasta> cargo test --release captura_loja`. Sem a variável, não faz nada.
    #[test]
    fn captura_loja() {
        let Some(d) = std::env::var_os("FEATHERNOTES_LOJA") else { return };
        let d = PathBuf::from(d);
        let tam = Size::new(1280.0, 800.0);
        let viagem = "# Viagem para a serra\n\nSaída **sexta às 7h**, volta no domingo.\n\n## Levar\n- [x] casaco e cachecol\n- [x] carregador do celular\n- [ ] remédio de enjoo\n- [ ] *garrafa de água*\n\n## Roteiro\n1. Café colonial na estrada\n2. Trilha da cachoeira (3 km)\n3. Fondue no sábado à noite\n\n> Reservar o chalé até quarta: `cód. 4821`\n\n[Mapa da trilha](https://example.com/trilha)\n";
        let lista = "Mercado\n\npão francês\nleite\ncafé em pó\nqueijo minas\nbanana\ncafé em grão para o escritório\nsabão\n";
        let dados = "{\n  \"nome\": \"Ana\",\n  \"cidade\": \"Curitiba\",\n  \"tarefas\": [\n    \"comprar café\",\n    \"ligar para o banco\"\n  ],\n  \"lembrete\": true\n}\n";
        let preparar = |escuro: bool| {
            let mut n = Notas::novo();
            n.escuro = escuro;
            n.prefs.configurado = true;
            n.prefs.invisiveis = false;
            n.postits.clear();
            n.abas = vec![
                Aba { conteudo: Some(Content::with_text(viagem)), ..Aba::nova(1, Some("/home/ana/Notas/Viagem.md".into())) },
                Aba { conteudo: Some(Content::with_text(lista)), ..Aba::nova(2, Some("/home/ana/Notas/mercado.txt".into())) },
                Aba { conteudo: Some(Content::with_text(dados)), ..Aba::nova(3, Some("/home/ana/Notas/perfil.json".into())) },
            ];
            n.ativa = 0;
            n
        };
        let foto = |n: &Notas, nome: &str| std::fs::write(d.join(nome), capture(&n.view(), tam, 1.0, &n.theme(), &mut Renderer::new(), None)).unwrap();

        foto(&preparar(false), "1-markdown.png");
        foto(&preparar(true), "2-escuro.png");

        let mut n = preparar(false);
        n.ativa = 1;
        n.busca = Some(Busca { termo: "café".into(), troca: "chá".into(), maiusculas: false, trocar: true, ..Default::default() });
        foto(&n, "3-localizar.png");

        let mut n = preparar(false);
        let notas = [("## Reunião às 15h\n- [x] pauta\n- [ ] **ata**", 0), ("Ligar para o dentista\nterça de manhã", 1), ("- [ ] pagar a luz\n- [x] renovar o seguro", 3)];
        for (i, (texto, cor)) in notas.iter().enumerate() {
            n.postits.push(PostIt { id: 70 + i as u64, conteudo: Content::with_text(texto), cor: *cor, aberto: true, fixo: false, posicao: None, excluido: false, confirmar: false, gravado: 0 });
            std::fs::write(d.join(format!("postit-{i}.png")), capture(&n.view_window(WindowId(70 + i as u64)), Size::new(280.0, 280.0), 1.0, &n.theme(), &mut Renderer::new(), None)).unwrap();
        }
        n.postits.push(PostIt { id: 79, conteudo: Content::with_text("Ideias para o blog"), cor: 2, aberto: false, fixo: false, posicao: None, excluido: true, confirmar: false, gravado: 0 });
        n.painel_postits = true;
        foto(&n, "4-postits.png");

        let mut n = preparar(false);
        n.ativa = 1;
        n.menu_cod = Some(false);
        foto(&n, "5-codificacao.png");

        let mut n = preparar(true);
        n.ativa = 2;
        foto(&n, "6-json.png");
    }
    /// Tempos das tarefas comuns num log grande: `cargo test --release medir_tempos -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn medir_tempos() {
        let pasta = std::env::temp_dir().join(format!("feathernotes-medir-{}", std::process::id()));
        std::fs::create_dir_all(&pasta).unwrap();
        for (nome, linhas) in [("nota", 2_000usize), ("log", 600_000)] {
            let arq = pasta.join(format!("{nome}.log"));
            let texto: String = (0..linhas).map(|i| format!("2026-11-16 10:{:02}:{:02} INFO servico[{i}] pedido concluido em {} ms usuario=joao\n", i / 60 % 60, i % 60, i % 997)).collect();
            std::fs::write(&arq, &texto).unwrap();
            let mb = texto.len() as f64 / 1e6;
            let t = |rotulo: &str, f: &mut dyn FnMut()| {
                let i = std::time::Instant::now();
                f();
                println!("{nome} ({mb:.1} MB) {rotulo}: {:.1} ms", i.elapsed().as_secs_f64() * 1e3);
            };
            let mut n = Notas::novo();
            n.prefs.configurado = true;
            let mut r = Renderer::new();
            let tam = Size::new(1280.0, 800.0);
            t("abrir", &mut || { let _ = n.update(Msg::Abertos(vec![arq.clone()])); });
            t("primeiro quadro", &mut || { capture(&n.view(), tam, 1.0, &n.theme(), &mut r, None); });
            t("quadro parado", &mut || { capture(&n.view(), tam, 1.0, &n.theme(), &mut r, None); });
            t("só view()", &mut || { let _ = n.view(); });
            t("tecla + quadro", &mut || { n.conteudo().insert("x"); let _ = n.update(Msg::Mudou); capture(&n.view(), tam, 1.0, &n.theme(), &mut r, None); });
            t("tecla + view()", &mut || { n.conteudo().insert("x"); let _ = n.update(Msg::Mudou); let _ = n.view(); });
            {
                // O log ao vivo: outro programa escreve no fim, com a aba sem alterações.
                let vivo = pasta.join(format!("{nome}-vivo.log"));
                std::fs::write(&vivo, &texto).unwrap();
                let mut n = Notas::novo();
                n.prefs.configurado = true;
                let _ = n.update(Msg::Abertos(vec![vivo.clone()]));
                capture(&n.view(), tam, 1.0, &n.theme(), &mut r, None);
                let mut f = std::fs::OpenOptions::new().append(true).open(&vivo).unwrap();
                let mut tempos: Vec<f64> = (0..9).map(|i| {
                    capture(&n.view(), tam, 1.0, &n.theme(), &mut r, None);
                    std::thread::sleep(Duration::from_millis(20));
                    std::io::Write::write_all(&mut f, format!("linha nova {i}\n").as_bytes()).unwrap();
                    let inicio = std::time::Instant::now();
                    let _ = n.update(Msg::Disco);
                    let _ = n.view();
                    inicio.elapsed().as_secs_f64() * 1e3
                }).collect();
                assert!(n.conteudo().text().ends_with("linha nova 8\n"));
                tempos.sort_by(f64::total_cmp);
                println!("{nome} ({mb:.1} MB) log cresceu + view() (mediana de 9): {:.2} ms", tempos[4]);
            }
            t("ir para o fim (Ctrl+End) + quadro", &mut || { n.conteudo().go_to_line(linhas); capture(&n.view(), tam, 1.0, &n.theme(), &mut r, None); });
            n.conteudo().go_to_line(1);
            n.busca = Some(Busca { termo: "servico[".to_string() + &(linhas - 5).to_string(), troca: String::new(), maiusculas: false, trocar: true, ..Default::default() });
            t("buscar perto do fim", &mut || { let _ = n.update(Msg::Proximo); });
            n.busca = Some(Busca { termo: "naoexiste".into(), troca: String::new(), maiusculas: false, trocar: true, ..Default::default() });
            t("buscar sem achar", &mut || { let _ = n.update(Msg::Proximo); });
            n.busca = Some(Busca { termo: "joao".into(), troca: "maria".into(), maiusculas: false, trocar: true, ..Default::default() });
            t("substituir tudo", &mut || { let _ = n.update(Msg::SubstituirTudo); });
            n.busca = None;
            t("cópia de recuperação", &mut || { let _ = n.update(Msg::Copiar); });
            let id = n.abas[n.ativa].id;
            t("salvar", &mut || { n.salvar(id, arq.clone()); });
            t("propriedades (1ª vez) + quadro", &mut || { n.propriedades = true; capture(&n.view(), tam, 1.0, &n.theme(), &mut r, None); });
            n.propriedades = false;
            t("Ctrl+A + quadro", &mut || { n.conteudo().select_all(); capture(&n.view(), tam, 1.0, &n.theme(), &mut r, None); });
            t("Ctrl+A, quadro seguinte", &mut || { capture(&n.view(), tam, 1.0, &n.theme(), &mut r, None); });
            n.conteudo().set_cursor(0, 0);
            let _ = n.update(Msg::Nova);
            t("trocar de aba (para a grande)", &mut || { let _ = n.update(Msg::Aba(n.abas.len() - 2)); capture(&n.view(), tam, 1.0, &n.theme(), &mut r, None); });
            t("trocar de aba (para a vazia)", &mut || { let _ = n.update(Msg::Aba(n.abas.len() - 1)); capture(&n.view(), tam, 1.0, &n.theme(), &mut r, None); });
        }
        let _ = std::fs::remove_dir_all(&pasta);
    }
}
