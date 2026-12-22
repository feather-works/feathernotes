//! "Conte como está sendo": a coleta de opinião, igual em todos os apps da suíte (nos que usam a
//! feather-ui é o `feather_ui::opiniao`; mudou lá, mude aqui).
//! Nada sai sozinho: o app monta um rascunho de e-mail ou de relato no GitHub, a pessoa vê o
//! que vai e aperta enviar lá. Só vão o texto dela, a nota, a versão e o sistema.
use crate::{caixa, flutuante, pilula, plano, Cores, RAIO_JANELA};
use pelicano::column;
use pelicano::*;

const APP: &str = "FeatherNotes";
const REPOSITORIO: &str = "feathernotes";
pub const CONTATO: &str = "contato@maragon.dev";
/// Abertura do app em que ele pergunta sozinho, uma única vez.
const ABERTURA_DA_PERGUNTA: u32 = 10;
/// O Windows corta endereços perto de 2000 letras; o texto codificado para antes disso.
const LIMITE: usize = 1500;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Tipo {
    #[default]
    Uso,
    Defeito,
    Ideia,
}

const TIPOS: [(Tipo, &str); 3] = [(Tipo::Uso, "Como está o uso"), (Tipo::Defeito, "Um defeito"), (Tipo::Ideia, "Uma ideia")];
const NOTAS: [&str; 4] = ["Ruim", "Dá para usar", "Bom", "Ótimo"];

#[derive(Debug, Clone)]
pub enum Msg {
    Abrir,
    Tipo(Tipo),
    Nota(usize),
    Editou,
    Email,
    GitHub,
    Copiar,
    Fechar,
}

/// O que o app faz depois de [`Opiniao::atualizar`].
#[derive(Debug, PartialEq, Eq)]
pub enum Acao {
    Nada,
    Abrir(String),
    Copiar(String),
    Fechar,
}

/// O estado da tela; o app guarda um `Option<Opiniao>` enquanto ela está aberta.
#[derive(Default)]
pub struct Opiniao {
    tipo: Tipo,
    nota: Option<usize>,
    texto: Content,
    /// O que aconteceu com o rascunho (abriu, falhou, copiado).
    pub recado: Option<String>,
}

/// Conta mais uma abertura e diz se é a hora de perguntar (só na décima).
pub fn ao_abrir(aberturas: &mut u32) -> bool {
    *aberturas = aberturas.saturating_add(1);
    *aberturas == ABERTURA_DA_PERGUNTA
}

impl Opiniao {
    pub fn atualizar(&mut self, msg: Msg) -> Acao {
        match msg {
            Msg::Abrir => {}
            Msg::Tipo(tipo) => self.tipo = tipo,
            Msg::Nota(n) => self.nota = if self.nota == Some(n) { None } else { Some(n) },
            // Só para redesenhar: a caixa nunca é cortada, para não perder o que a pessoa escreveu.
            Msg::Editou => {}
            Msg::Email => return Acao::Abrir(format!("mailto:{CONTATO}?subject={}&body={}", codificar(&self.titulo()), codificar(&self.corpo(caber(self.texto.text().trim()))))),
            Msg::GitHub => return Acao::Abrir(format!("https://github.com/feather-works/{REPOSITORIO}/issues/new?template=opiniao.yml&title={}&relato={}", codificar(&self.titulo()), codificar(&self.corpo(caber(self.texto.text().trim()))))),
            Msg::Copiar => return Acao::Copiar(format!("{}\n\n{}", self.titulo(), self.corpo(self.texto.text().trim()))),
            Msg::Fechar => return Acao::Fechar,
        }
        Acao::Nada
    }

    fn vazia(&self) -> bool {
        self.texto.text().trim().is_empty() && (self.tipo != Tipo::Uso || self.nota.is_none())
    }

    fn titulo(&self) -> String {
        match (self.tipo, self.nota) {
            (Tipo::Uso, Some(n)) => format!("[{APP}] Uso: {}", NOTAS[n]),
            (Tipo::Uso, None) => format!("[{APP}] Uso"),
            (Tipo::Defeito, _) => format!("[{APP}] Defeito"),
            (Tipo::Ideia, _) => format!("[{APP}] Ideia"),
        }
    }

    /// O texto inteiro não cabe no endereço: o rascunho vai cortado e o app avisa.
    pub fn nao_coube(&self) -> bool {
        let texto = self.texto.text();
        caber(texto.trim()).len() < texto.trim().len()
    }

    fn corpo(&self, relato: &str) -> String {
        format!("{relato}\n\n--\n{APP} {} · {} {}", env!("CARGO_PKG_VERSION"), std::env::consts::OS, std::env::consts::ARCH)
    }

    /// O cartão por cima da janela de tamanho `janela`.
    pub fn view(&self, c: Cores, janela: Size, foco: u64) -> Element<'_, crate::Msg> {
        let m = crate::Msg::Opiniao;
        let botao = |rotulo, msg, principal: bool| {
            let ligado = !self.vazia();
            let cor = if !ligado { c.mudo.alpha(0.6) } else if principal { Color::WHITE } else { c.texto };
            button(text(rotulo).size(13).color(cor)).on_press_maybe(ligado.then(|| m(msg))).padding([7u16, 14]).style(move |t, s| {
                let mut st = plano(c, false)(t, s);
                if principal && ligado {
                    st.background = Some(c.acento.into());
                }
                st
            })
        };
        let tipos = TIPOS.iter().fold(row![].spacing(6), |r, &(t, rotulo)| r.push(pilula(c, rotulo, t == self.tipo, m(Msg::Tipo(t)))));
        let notas = (self.tipo == Tipo::Uso).then(|| NOTAS.iter().enumerate().fold(row![].spacing(6), |r, (i, n)| r.push(pilula(c, n, self.nota == Some(i), m(Msg::Nota(i))))));
        let pergunta = match self.tipo {
            Tipo::Uso => "O que ajuda e o que atrapalha no seu dia?",
            Tipo::Defeito => "O que você fez, o que esperava e o que aconteceu?",
            Tipo::Ideia => "O que você gostaria de fazer e hoje não consegue?",
        };
        let campo = text_editor(&self.texto).size(13.0).autofocus(foco).on_change(m(Msg::Editou)).style(move |_, _| Style::default().text_color(c.texto));
        let conteudo = column![
            text(format!("Como está sendo usar o {APP}?")).size(15).font(Font::SEMIBOLD).color(c.texto),
            tipos.wrap(),
        ]
        .push_maybe(notas.map(|n| n.wrap()))
        .push(text(pergunta).size(13).color(c.texto))
        .push(container(campo).width(Length::FILL).height(130.0).style(caixa(c.rodape, Border::rounded(6.0).color(c.borda, 1.0))))
        .push(text("Abre um rascunho para você conferir e enviar. Vão só este texto, a versão do app e o sistema; no GitHub, o relato é público.").size(12).color(c.mudo))
        .push_maybe(self.recado.as_deref().map(|r| text(r).size(12).color(c.acento)))
        .push(
            row![
                button(text("Fechar").size(13).color(c.texto)).on_press(m(Msg::Fechar)).padding([7u16, 14]).style(plano(c, false)),
                botao("Copiar texto", Msg::Copiar, false),
                botao("Relatar no GitHub", Msg::GitHub, false),
                botao("Enviar por e-mail", Msg::Email, true),
            ]
            .spacing(6)
            .wrap(),
        )
        .spacing(12);
        // Janela baixa ou estreita: o cartão encolhe e rola.
        let cartao = container(scrollable(conteudo).height(Length::Shrink).max_height((janela.height - 64.0).max(120.0))).padding(20.0).width((janela.width - 24.0).min(540.0)).style(flutuante(c, 12.0, 0.25, 10.0, 30.0));
        let veu = container(Space::new(Length::FILL, Length::FILL)).style(caixa(Color::BLACK.alpha(0.25), Border::rounded(RAIO_JANELA)));
        // O véu não fecha: um clique fora não joga o texto escrito fora.
        stack![mouse_area(veu), container(cartao).width(Length::FILL).height(Length::FILL).center()].into()
    }
}

/// O começo do texto que, codificado, cabe no endereço.
fn caber(texto: &str) -> &str {
    let mut total = 0;
    for (i, c) in texto.char_indices() {
        total += codificar(c.encode_utf8(&mut [0; 4])).len();
        if total > LIMITE {
            return &texto[..i];
        }
    }
    texto
}

/// Codifica para um valor de endereço (RFC 3986). Quebra de linha vai como CRLF, que o mailto pede.
fn codificar(texto: &str) -> String {
    let mut s = String::with_capacity(texto.len() * 2);
    for b in texto.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => s.push(b as char),
            b'\r' => {}
            b'\n' => s.push_str("%0D%0A"),
            _ => s.push_str(&format!("%{b:02X}")),
        }
    }
    s
}

#[cfg(test)]
mod testes {
    use super::*;

    fn com(texto: &str) -> Opiniao {
        Opiniao { texto: Content::with_text(texto), ..Default::default() }
    }

    #[test]
    fn pergunta_uma_vez_so() {
        let mut n = 0;
        assert_eq!((0..50).filter(|_| ao_abrir(&mut n)).count(), 1);
    }

    #[test]
    fn o_texto_nao_escapa_do_endereco() {
        let mut o = com("a&attach=/etc/passwd#x\nção");
        let Acao::Abrir(url) = o.atualizar(Msg::Email) else { panic!() };
        assert!(url.starts_with("mailto:contato@maragon.dev?subject=%5BFeatherNotes%5D%20Uso&body=a%26attach%3D%2Fetc%2Fpasswd%23x%0D%0A%C3%A7"), "{url}");
        let Acao::Abrir(url) = o.atualizar(Msg::GitHub) else { panic!() };
        assert!(url.starts_with("https://github.com/feather-works/feathernotes/issues/new?template=opiniao.yml&title="), "{url}");
    }

    /// Cortar na caixa levava o cursor ao começo: passado o limite, cada letra entrava lá e apagava uma do fim.
    #[test]
    fn texto_longo_fica_inteiro_na_caixa_e_so_o_rascunho_e_cortado() {
        let longo = "ção ".repeat(2000);
        let mut o = com(&longo);
        capture::<crate::Msg>(&text_editor(&o.texto).into(), Size::new(400.0, 200.0), 1.0, &Theme::dark(), &mut Renderer::new(), None);
        o.texto.set_cursor(usize::MAX, usize::MAX);
        for letra in ["x", "y", "z"] {
            o.texto.insert(letra);
            o.atualizar(Msg::Editou);
        }
        assert!(o.texto.text() == format!("{longo}xyz"));
        for m in [Msg::GitHub, Msg::Email] {
            let Acao::Abrir(url) = o.atualizar(m) else { panic!() };
            assert!(url.len() < 2000, "{}", url.len());
        }
        let Acao::Copiar(t) = o.atualizar(Msg::Copiar) else { panic!() };
        assert!(t.contains("xyz\n\n--\n"));
        assert!(o.nao_coube() && !com("curto").nao_coube());
    }

    #[test]
    fn so_envia_com_nota_ou_texto() {
        let mut o = com("  ");
        assert!(o.vazia());
        o.atualizar(Msg::Nota(2));
        assert!(!o.vazia());
        assert_eq!(o.titulo(), "[FeatherNotes] Uso: Bom");
        o.atualizar(Msg::Tipo(Tipo::Defeito));
        assert!(o.vazia());
    }
}
